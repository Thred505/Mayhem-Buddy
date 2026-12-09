//! The pick tracker: turns what the card reader saw, and where the player clicked, into picks.
//! A click inside a card's frame chooses it; a name change in that card's slot afterwards means the
//! click was a reroll. Cards that close without a chosen card make an unknown pick: Augur never
//! guesses. "A run of missed looks closes the cards" and "two of the same cards back means the
//! same screen" are Hexsight's rules from real games (adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md)).

use crate::game::EVENT_CARDS;
use crate::geometry::Rect;

/// Looks without cards in a row before the cards count as closed: about a second at the cards-up
/// pace (`game::SCAN_CARDS`), so a flicker or a reroll's flip doesn't close them.
const MISSES_TO_CLOSE: u8 = 5;
/// Cards back in this many of the slots of the screen that just closed: the same screen.
const SAME_SCREEN: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Known(i64),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The cards came up, or their number changed: the augment in each slot, left to right, when
    /// it was read.
    Shown(Vec<Option<i64>>),
    Rerolled {
        slot: usize,
        from: i64,
        to: i64,
    },
    /// A click inside the frame of card `slot`.
    Chose(usize),
    /// Card `slot` changed after a click on it: that click was a reroll.
    ChoiceCleared(usize),
    Picked(i64),
    /// The cards closed with no card chosen; `clicks` is how many clicks (anywhere) the screen got.
    UnknownPick {
        clicks: usize,
    },
    /// The cards that closed are back: that close wasn't a pick, and its pick is dropped.
    Reopened,
}

#[derive(Debug)]
struct Screen {
    slots: Vec<Option<i64>>,
    frames: Vec<Rect>,
    chosen: Option<usize>,
    misses: u8,
    clicks: usize,
}

#[derive(Debug, Default)]
pub struct Tracker {
    screen: Option<Screen>,
    /// The slots of the last screen that closed, until the next one shows.
    closed: Option<Vec<Option<i64>>>,
    picks: Vec<Pick>,
}

impl Tracker {
    /// The picks so far, in order.
    pub fn picks(&self) -> &[Pick] {
        &self.picks
    }

    /// The augments picked so far, in order, for the notes.
    pub fn known(&self) -> Vec<i64> {
        self.picks.iter().filter_map(|p| if let Pick::Known(id) = p { Some(*id) } else { None }).collect()
    }

    pub fn cards_up(&self) -> bool {
        self.screen.is_some()
    }

    /// The slots of the last screen that closed, until the next one shows: the screen the newest
    /// pick came from, as it closed.
    pub fn closed(&self) -> Option<&[Option<i64>]> {
        self.closed.as_deref()
    }

    /// The augment in each slot of the cards that are up.
    pub fn slots(&self) -> Option<Vec<Option<i64>>> {
        self.screen.as_ref().map(|s| s.slots.clone())
    }

    /// A look that found the cards: the augment read in each slot, and each card's frame on screen
    /// (one per slot).
    pub fn seen(&mut self, slots: &[Option<i64>], frames: Vec<Rect>) -> Vec<Event> {
        let mut out = Vec::new();
        if let Some(s) = self.screen.as_mut() {
            s.misses = 0;
            s.frames = frames.clone();
            if s.slots.len() != slots.len() {
                // Read as three cards, then four (or back): start the slots again.
                (s.slots, s.chosen) = (slots.to_vec(), None);
                return vec![Event::Shown(slots.to_vec())];
            }
            // Two or more cards changed at once: a new screen replaced this one. A reroll changes
            // one card, and a card that couldn't be read this look doesn't count as changed.
            let both = s.slots.iter().zip(slots).filter(|(a, b)| a.is_some() && b.is_some());
            let changed = both.filter(|(a, b)| a != b).count();
            if changed >= 2 {
                let mut out = self.close();
                self.screen =
                    Some(Screen { slots: slots.to_vec(), frames, chosen: None, misses: 0, clicks: 0 });
                out.push(Event::Shown(slots.to_vec()));
                return out;
            }
            for (k, &read) in slots.iter().enumerate() {
                match (s.slots[k], read) {
                    (Some(from), Some(to)) if from != to => {
                        out.push(Event::Rerolled { slot: k, from, to });
                        if s.chosen == Some(k) {
                            s.chosen = None;
                            out.push(Event::ChoiceCleared(k));
                        }
                        s.slots[k] = Some(to);
                    }
                    (None, Some(to)) => s.slots[k] = Some(to),
                    _ => {}
                }
            }
            return out;
        }
        if let Some(last) = self.closed.take() {
            let same = slots.iter().flatten().filter(|id| last.contains(&Some(**id))).count();
            if same >= SAME_SCREEN {
                self.picks.pop();
                out.push(Event::Reopened);
            }
        }
        self.screen = Some(Screen { slots: slots.to_vec(), frames, chosen: None, misses: 0, clicks: 0 });
        out.push(Event::Shown(slots.to_vec()));
        out
    }

    /// A look without cards, or with fewer than two names read.
    pub fn missed(&mut self) -> Vec<Event> {
        let Some(s) = self.screen.as_mut() else { return vec![] };
        s.misses += 1;
        if s.misses < MISSES_TO_CLOSE {
            return vec![];
        }
        self.close()
    }

    /// Close the screen that is up: record its pick, known if the chosen card was read.
    fn close(&mut self) -> Vec<Event> {
        let Some(s) = self.screen.take() else { return vec![] };
        let pick = s.chosen.and_then(|k| s.slots.get(k).copied().flatten());
        self.closed = Some(s.slots);
        match pick {
            Some(id) => {
                self.picks.push(Pick::Known(id));
                vec![Event::Picked(id)]
            }
            None => {
                self.picks.push(Pick::Unknown);
                vec![Event::UnknownPick { clicks: s.clicks }]
            }
        }
    }

    /// A left click at (`x`, `y`), in screen pixels.
    pub fn click(&mut self, x: i32, y: i32) -> Vec<Event> {
        let Some(s) = self.screen.as_mut() else { return vec![] };
        s.clicks += 1;
        let inside = |f: &Rect| x >= f.x && x < f.x + f.w && y >= f.y && y < f.y + f.h;
        match s.frames.iter().position(inside) {
            Some(k) => {
                s.chosen = Some(k);
                vec![Event::Chose(k)]
            }
            None => vec![],
        }
    }
}

/// One line of the post-game check: a recorded pick next to the match history's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Match(i64),
    Mismatch {
        recorded: i64,
        history: i64,
    },
    /// An unknown pick; the history says what it was.
    Unknown {
        history: i64,
    },
    /// Recorded, not in the history.
    Extra(Pick),
}

/// The post-game check: a line per recorded pick, in pick order, and the history's picks left
/// over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickCheck {
    pub lines: Vec<Check>,
    /// In the history, lined up with no recorded pick, in its order: an event's holder or extra
    /// picks, or a pick Augur didn't see.
    pub extras: Vec<i64>,
}

/// Line the recorded picks up with the match history's, where `known` says an id is an augment
/// (one that isn't, such as an event's holder, never stands for a pick). The history lists an
/// event's card (`EVENT_CARDS`) out of place, so: first an event's card matches wherever the history
/// has it; then the longest run of the other picks the two share in order; then a recorded pick
/// found elsewhere in the history matches out of place; then, between two picks matched in order,
/// what's left pairs up from the right when the history has more (its extras come first), from the
/// left otherwise; last, an unknown pick or an event's card still left stands for an event's card
/// still left.
pub fn check(recorded: &[Pick], history: &[i64], known: impl Fn(i64) -> bool) -> PickCheck {
    let n = recorded.len();
    // Each recorded pick's history index, and whether it matches.
    let mut paired: Vec<Option<(usize, bool)>> = vec![None; n];
    let mut used = vec![false; history.len()];
    let anywhere = |paired: &mut [Option<(usize, bool)>], used: &mut [bool], which: fn(i64) -> bool| {
        for i in 0..n {
            let Pick::Known(id) = recorded[i] else { continue };
            if paired[i].is_none()
                && which(id)
                && let Some(j) = (0..history.len()).find(|&j| !used[j] && history[j] == id)
            {
                (paired[i], used[j]) = (Some((j, true)), true);
            }
        }
    };
    anywhere(&mut paired, &mut used, |id| EVENT_CARDS.contains(&id));
    let rest: Vec<usize> = (0..n).filter(|&i| paired[i].is_none()).collect();
    let open: Vec<usize> = (0..history.len()).filter(|&j| !used[j] && known(history[j])).collect();
    let (r, m) = (rest.len(), open.len());
    let same = |a: usize, k: usize| recorded[rest[a]] == Pick::Known(history[open[k]]);
    // The longest shared run from each (a, k) on.
    let mut run = vec![vec![0usize; m + 1]; r + 1];
    for a in (0..r).rev() {
        for k in (0..m).rev() {
            run[a][k] = if same(a, k) { run[a + 1][k + 1] + 1 } else { run[a + 1][k].max(run[a][k + 1]) };
        }
    }
    let mut in_order = Vec::new();
    let (mut a, mut k) = (0, 0);
    while a < r && k < m {
        if same(a, k) {
            let (i, j) = (rest[a], open[k]);
            (paired[i], used[j]) = (Some((j, true)), true);
            in_order.push((i, j));
            (a, k) = (a + 1, k + 1);
        } else if run[a + 1][k] >= run[a][k + 1] {
            a += 1;
        } else {
            k += 1;
        }
    }
    anywhere(&mut paired, &mut used, |_| true);
    // The gaps before, between and after the picks matched in order.
    let mut from = (0, 0);
    for (end_i, end_j) in in_order.iter().copied().chain([(n, history.len())]) {
        let picks: Vec<usize> = (from.0..end_i).filter(|&i| paired[i].is_none()).collect();
        let left: Vec<usize> =
            open.iter().copied().filter(|&j| j >= from.1 && j < end_j && !used[j]).collect();
        let (picks, left) = if left.len() > picks.len() {
            (&picks[..], &left[left.len() - picks.len()..])
        } else {
            (&picks[..left.len()], &left[..])
        };
        for (&i, &j) in picks.iter().zip(left) {
            (paired[i], used[j]) = (Some((j, false)), true);
        }
        from = (end_i + 1, end_j + 1);
    }
    // A pick still left that is unknown or an event's card is an event's card the history still
    // has, in order: an event's screen closed without a click, or one card read as another.
    let left: Vec<usize> = (0..n)
        .filter(|&i| paired[i].is_none())
        .filter(|&i| {
            matches!(recorded[i], Pick::Unknown)
                || matches!(recorded[i], Pick::Known(id) if EVENT_CARDS.contains(&id))
        })
        .collect();
    let cards: Vec<usize> =
        (0..history.len()).filter(|&j| !used[j] && EVENT_CARDS.contains(&history[j])).collect();
    for (&i, &j) in left.iter().zip(&cards) {
        (paired[i], used[j]) = (Some((j, false)), true);
    }
    let lines = (0..n)
        .map(|i| match (recorded[i], paired[i]) {
            (_, Some((j, true))) => Check::Match(history[j]),
            (Pick::Known(r), Some((j, false))) => Check::Mismatch { recorded: r, history: history[j] },
            (Pick::Unknown, Some((j, _))) => Check::Unknown { history: history[j] },
            (p, None) => Check::Extra(p),
        })
        .collect();
    let extras = (0..history.len()).filter(|&j| !used[j]).map(|j| history[j]).collect();
    PickCheck { lines, extras }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Layout, card_frames};

    const GAME: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    // Card centers at 1080p: 592, 960, 1328; frames from y 227 to 691.
    const MIDDLE: (i32, i32) = (960, 450);
    const REROLL_BUTTON: (i32, i32) = (960, 760);

    /// Enough looks without cards to close them; returns what the last look said.
    fn close_cards(t: &mut Tracker) -> Vec<Event> {
        for _ in 1..MISSES_TO_CLOSE {
            assert_eq!(t.missed(), vec![], "still up");
        }
        t.missed()
    }

    fn frames() -> Vec<Rect> {
        card_frames(GAME, Layout::Three)
    }

    const ABC: [Option<i64>; 3] = [Some(1), Some(2), Some(3)];

    #[test]
    fn a_click_on_a_card_then_the_cards_closing_is_a_pick() {
        let mut t = Tracker::default();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Shown(ABC.to_vec())]);
        assert!(t.cards_up());
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![Event::Chose(1)]);
        for _ in 1..MISSES_TO_CLOSE {
            assert_eq!(t.missed(), vec![], "a flicker or a reroll's flip hides the cards for a moment");
        }
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.known(), vec![2]);
        assert!(!t.cards_up());
    }

    #[test]
    fn a_found_look_between_misses_keeps_the_cards_up() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        t.seen(&ABC, frames());
        assert_eq!(t.missed(), vec![]);
        assert!(t.cards_up());
    }

    #[test]
    fn clicks_outside_the_frames_choose_nothing() {
        let mut t = Tracker::default();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "no cards up");
        t.seen(&ABC, frames());
        assert_eq!(t.click(REROLL_BUTTON.0, REROLL_BUTTON.1), vec![]);
        assert_eq!(t.click(776, 450), vec![], "between two cards");
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 2 }]);
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_reroll_changes_one_slot_and_clears_a_click_on_it() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        // A click that landed on the middle card's reroll button, inside the frame estimate.
        t.click(MIDDLE.0, 680);
        assert_eq!(
            t.seen(&[Some(1), Some(9), Some(3)], frames()),
            vec![Event::Rerolled { slot: 1, from: 2, to: 9 }, Event::ChoiceCleared(1)]
        );
        assert_eq!(t.slots(), Some(vec![Some(1), Some(9), Some(3)]));
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 1 }]);
    }

    #[test]
    fn a_reroll_seen_while_another_card_is_unread_is_still_a_reroll() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        // A click on the left card's reroll button, inside the frame estimate.
        t.click(592, 680);
        // The next look: the left card rerolled, and a tooltip hides the middle one.
        assert_eq!(
            t.seen(&[Some(9), None, Some(3)], frames()),
            vec![Event::Rerolled { slot: 0, from: 1, to: 9 }, Event::ChoiceCleared(0)]
        );
        assert_eq!(t.picks(), &[], "no pick recorded");
        assert!(t.cards_up());
    }

    #[test]
    fn two_cards_changed_while_a_third_is_unread_is_a_new_screen() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(
            t.seen(&[Some(4), None, Some(6)], frames()),
            vec![Event::Picked(2), Event::Shown(vec![Some(4), None, Some(6)])]
        );
    }

    #[test]
    fn closing_the_cards_takes_about_a_second_of_looks() {
        assert_eq!(
            crate::game::SCAN_CARDS * MISSES_TO_CLOSE as u32,
            std::time::Duration::from_secs(1),
            "the close waits out a reroll's flip at the cards-up pace"
        );
    }

    #[test]
    fn a_slot_read_late_fills_in_without_a_reroll() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(t.seen(&ABC, frames()), vec![]);
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "an unread slot keeps its name");
        assert_eq!(t.slots(), Some(ABC.to_vec()));
    }

    #[test]
    fn the_same_cards_coming_back_undo_the_close() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        assert_eq!(t.picks(), &[Pick::Unknown]);
        // The player only put the pick off (or a reroll hid the cards for a few looks).
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::Reopened, Event::Shown(vec![Some(1), None, Some(3)])]
        );
        assert_eq!(t.picks(), &[]);
        // New cards after a close are a new screen.
        t.click(MIDDLE.0, MIDDLE.1);
        close_cards(&mut t);
        assert_eq!(t.picks(), &[Pick::Unknown], "the middle slot was never read");
        assert_eq!(
            t.seen(&[Some(4), Some(5), Some(6)], frames()),
            vec![Event::Shown(vec![Some(4), Some(5), Some(6)])]
        );
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    const DEF: [Option<i64>; 3] = [Some(4), Some(5), Some(6)];

    #[test]
    fn a_screen_replaced_at_once_records_the_first_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.seen(&DEF, frames()), vec![Event::Picked(2), Event::Shown(DEF.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.slots(), Some(DEF.to_vec()));
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 0 }], "clicks do not carry over");
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Unknown]);
    }

    #[test]
    fn a_screen_replaced_at_once_with_no_click_is_an_unknown_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::UnknownPick { clicks: 0 }, Event::Shown(DEF.to_vec())]
        );
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_reopen_after_a_known_pick_drops_that_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(t.picks(), &[]);
    }

    #[test]
    fn four_cards_have_four_frames_to_click() {
        let mut t = Tracker::default();
        let four = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(t.seen(&four, card_frames(GAME, Layout::Four)), vec![Event::Shown(four.to_vec())]);
        assert_eq!(
            t.click(1512, 450),
            vec![Event::Chose(3)],
            "the fourth card, right of the three-card frames"
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(4)]);
    }

    #[test]
    fn a_screen_read_again_as_four_cards_starts_its_slots_again() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), Some(2), None], frames());
        t.click(MIDDLE.0, MIDDLE.1);
        let four = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(t.seen(&four, card_frames(GAME, Layout::Four)), vec![Event::Shown(four.to_vec())]);
        assert_eq!(
            close_cards(&mut t),
            vec![Event::UnknownPick { clicks: 1 }],
            "the click was on the old layout"
        );
    }

    #[test]
    fn checks_the_picks_against_the_match_history() {
        let any = |_| true;
        let recorded = [Pick::Known(1), Pick::Known(2), Pick::Unknown, Pick::Known(4)];
        let lines = vec![
            Check::Match(1),
            Check::Mismatch { recorded: 2, history: 5 },
            Check::Unknown { history: 3 },
            Check::Extra(Pick::Known(4)),
        ];
        assert_eq!(check(&recorded, &[1, 5, 3], any), PickCheck { lines, extras: vec![] });
        let one = check(&[Pick::Known(1)], &[1, 2], any);
        assert_eq!(one, PickCheck { lines: vec![Check::Match(1)], extras: vec![2] });
        assert_eq!(check(&[], &[], any), PickCheck::default());
        assert_eq!(check(&[], &[7], any), PickCheck { lines: vec![], extras: vec![7] });
    }

    /// The Pentakill event's holder (never a card), and its cards HEAVY, POWER, THRASH and DOOM.
    const HOLDER: i64 = 3176;
    const HEAVY: i64 = EVENT_CARDS[0];
    const POWER: i64 = EVENT_CARDS[1];
    const THRASH: i64 = EVENT_CARDS[2];
    const DOOM: i64 = EVENT_CARDS[3];

    fn augment(id: i64) -> bool {
        id != HOLDER
    }

    #[test]
    fn an_event_s_holder_and_picks_listed_first_shift_nothing() {
        // Riven: Pursuit of Haste (1), then HEAVY on the screen after it, Recursion (2), Slap Around
        // (3), Transmute: Chaos (4), and THRASH at 18; the history has six slots, the holder first.
        let k = Pick::Known;
        let recorded = [k(1), k(HEAVY), k(2), k(3), k(4), k(THRASH)];
        let c = check(&recorded, &[HOLDER, HEAVY, 1, 2, 3, 4], augment);
        let lines = vec![
            Check::Match(1),
            Check::Match(HEAVY),
            Check::Match(2),
            Check::Match(3),
            Check::Match(4),
            Check::Extra(k(THRASH)),
        ];
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // Darius: the same, five picks.
        let c = check(&[k(5), k(HEAVY), k(6), k(7), k(8)], &[HOLDER, HEAVY, 5, 6, 7, 8], augment);
        assert_eq!(c.lines, [5, HEAVY, 6, 7, 8].map(Check::Match));
        assert_eq!(c.extras, vec![HOLDER]);
        // An event's card listed first doesn't take the place of the picks around it.
        let c = check(&[Pick::Unknown, k(1), k(HEAVY), k(2)], &[HEAVY, 9, 1, 2], augment);
        let lines =
            vec![Check::Unknown { history: 9 }, Check::Match(1), Check::Match(HEAVY), Check::Match(2)];
        assert_eq!(c, PickCheck { lines, extras: vec![] });
        // An event's screen closed without a click: the unknown pick is the history's card.
        let c = check(&[k(5), Pick::Unknown, k(6), k(7), k(8)], &[HOLDER, HEAVY, 5, 6, 7, 8], augment);
        let mut lines = vec![Check::Match(5), Check::Unknown { history: HEAVY }];
        lines.extend([6, 7, 8].map(Check::Match));
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // An event's card read as another of them: a mismatch with the history's.
        let c = check(&[k(1), k(2), k(3), k(4), k(POWER)], &[HOLDER, HEAVY, 1, 2, 3, 4], augment);
        let mut lines = [1, 2, 3, 4].map(Check::Match).to_vec();
        lines.push(Check::Mismatch { recorded: POWER, history: HEAVY });
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // The holder never stands for a pick, even beside an unknown one.
        let c = check(&[Pick::Unknown, k(9)], &[HOLDER, 10, 9], augment);
        assert_eq!(c.lines, vec![Check::Unknown { history: 10 }, Check::Match(9)]);
        assert_eq!(c.extras, vec![HOLDER]);
    }

    #[test]
    fn a_misread_pick_is_a_mismatch_in_its_place_and_extras_come_from_the_history_s_front() {
        let k = Pick::Known;
        // Smolder: an unknown pick, then Take'em Down Down Down (12) misread as DOOM.
        let c = check(&[Pick::Unknown, k(DOOM), k(13)], &[11, 12, 13], augment);
        let lines = vec![
            Check::Unknown { history: 11 },
            Check::Mismatch { recorded: DOOM, history: 12 },
            Check::Match(13),
        ];
        assert_eq!(c, PickCheck { lines, extras: vec![] });
        // More in the history than recorded between two matches: the first ones are the extras.
        let c = check(&[k(1), k(9), k(4)], &[1, 2, 3, 4], augment);
        assert_eq!(
            c.lines,
            vec![Check::Match(1), Check::Mismatch { recorded: 9, history: 3 }, Check::Match(4)]
        );
        assert_eq!(c.extras, vec![2]);
        // More recorded than the history has: the last ones aren't in it.
        let c = check(&[k(1), k(8), k(9)], &[1, 2], augment);
        assert_eq!(
            c.lines,
            vec![Check::Match(1), Check::Mismatch { recorded: 8, history: 2 }, Check::Extra(k(9))]
        );
        // A pick out of place matches there; the rest lines up around it.
        let c = check(&[k(1), k(2), k(3)], &[2, 1, 3], augment);
        assert_eq!(c.lines, [1, 2, 3].map(Check::Match));
    }
}
