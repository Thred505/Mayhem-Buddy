//! Which allocation is which from one memory reading to the next: the reading that first saw
//! each, the first game's start to measure growth from, the allocation that grew most by each game's
//! start, and the five largest as the lines name them. All on the game loop's thread, at the readings
//! it already takes.

use crate::resources::{Memory, mb};
use crate::walk::{Allocation, HeapIs};

/// How many allocations a line names.
pub const SHOWN: usize = 5;
/// Growth below this isn't looked into.
pub const GREW_FROM: u64 = 1 << 20;

/// A memory reading, as the one that first saw an allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAt {
    BeforeWindows,
    Windows,
    OcrLibrary,
    /// Game n's start (n counts the run's games).
    GameStart(u64),
    /// A second after a champion select, with n games played before it.
    ChampSelect(u64),
    GameEnd(u64),
    AfterEnd(u64),
    /// The same game's start again (its session lost a moment, maybe mid-game): it names what it saw
    /// first, but is no game's start to measure from.
    StartAgain(u64),
    /// An idle mark: whole minutes into the spell, after `games` games.
    Idle {
        minutes: u64,
        games: u64,
    },
}

impl ReadAt {
    pub fn text(self) -> String {
        match self {
            ReadAt::BeforeWindows => "before the windows".into(),
            ReadAt::Windows => "the windows".into(),
            ReadAt::OcrLibrary => "the OCR library".into(),
            ReadAt::GameStart(n) => format!("game {n}'s start"),
            ReadAt::ChampSelect(0) => "the first champion select".into(),
            ReadAt::ChampSelect(n) => format!("the champion select after game {n}"),
            ReadAt::GameEnd(n) => format!("game {n}'s end"),
            ReadAt::AfterEnd(n) => format!("a second after game {n}'s end"),
            ReadAt::StartAgain(n) => format!("game {n}'s start again"),
            ReadAt::Idle { minutes, games: 0 } => format!("{minutes} min idle before any game"),
            ReadAt::Idle { minutes, games } => format!("{minutes} min idle after game {games}"),
        }
    }
}

/// One of a reading's largest allocations, as its line names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub committed: u64,
    pub reserved: u64,
    pub heap: Option<HeapIs>,
    pub since: ReadAt,
}

/// The allocation that grew most by a game's start (`at`): by `grew` since `from` (the first game's
/// start, or its first reading when that came later); first seen at `since`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grown {
    pub base: usize,
    pub reserved: u64,
    pub committed: u64,
    pub grew: u64,
    pub from: ReadAt,
    pub at: ReadAt,
    pub since: ReadAt,
}

/// What growth can be measured against so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Against {
    /// No game's start yet.
    NoGame,
    /// Only the first game's start: no later one to compare with it.
    OneStart(ReadAt),
    /// A later game's start was compared with the first one's.
    Starts(ReadAt),
    /// The target chosen at this game's start has gone from the readings since.
    Gone(ReadAt),
}

/// The readings so far.
#[derive(Debug, Default)]
pub struct Allocs {
    /// Each followed allocation's base, the reading that first saw it and what it held then, by base.
    born: Vec<(usize, ReadAt, u64)>,
    /// The first game's start, and what each allocation held then, by base.
    first: Option<(ReadAt, Vec<(usize, u64)>)>,
    /// Whether a later game's start was compared with it.
    compared: bool,
    /// The allocation that grew most by the last game's start: that game's scans look at it.
    target: Option<Grown>,
    /// The game's start that chose a target which has gone since.
    gone: Option<ReadAt>,
}

impl Allocs {
    /// Take `m`'s allocations and name its largest (`m.shown`). At a game's start, the first one
    /// is kept to measure from, and each later one chooses the target. A reading with none (Windows
    /// couldn't say) changes nothing.
    pub fn see(&mut self, m: &mut Memory, at: ReadAt) {
        let found = std::mem::take(&mut m.found);
        if found.is_empty() {
            return;
        }
        let mut born: Vec<(usize, ReadAt, u64)> =
            found.iter().map(|a| self.born_of(a.base).unwrap_or((a.base, at, a.committed))).collect();
        born.sort_unstable_by_key(|b| b.0);
        self.born = born;
        // What this reading no longer has is gone: a base made again later is a new allocation, measured
        // from its new birth, and a gone target isn't scanned.
        let born = &self.born;
        let here = |base: usize| born.binary_search_by_key(&base, |b| b.0).is_ok();
        if let Some((_, held)) = self.first.as_mut() {
            held.retain(|&(base, _)| here(base));
        }
        if let Some(t) = self.target
            && !here(t.base)
        {
            (self.target, self.gone) = (None, Some(t.at));
        }
        if matches!(at, ReadAt::GameStart(_)) {
            if self.first.is_none() {
                let mut held: Vec<(usize, u64)> = found.iter().map(|a| (a.base, a.committed)).collect();
                held.sort_unstable();
                self.first = Some((at, held));
            } else {
                self.compared = true;
                (self.target, self.gone) = (self.grown_by(&found, at), None);
            }
        }
        m.shown = found
            .iter()
            .take(SHOWN)
            .map(|a| Shown {
                committed: a.committed,
                reserved: a.reserved,
                heap: a.heap,
                since: self.born_of(a.base).map_or(at, |b| b.1),
            })
            .collect();
    }

    /// Whether the last reading had an allocation at `base`.
    pub fn seen(&self, base: usize) -> bool {
        self.born_of(base).is_some()
    }

    fn born_of(&self, base: usize) -> Option<(usize, ReadAt, u64)> {
        self.born.binary_search_by_key(&base, |b| b.0).ok().map(|i| self.born[i])
    }

    /// Of a game's start's `found`, the one that grew most since the first game's start (since its
    /// first reading when that came later), by `GREW_FROM` or more.
    fn grown_by(&self, found: &[Allocation], at: ReadAt) -> Option<Grown> {
        let (first_at, held) = self.first.as_ref()?;
        found
            .iter()
            .filter_map(|a| {
                let (_, since, born_held) = self.born_of(a.base)?;
                let (from, then) = match held.binary_search_by_key(&a.base, |&(b, _)| b) {
                    Ok(i) => (*first_at, held[i].1),
                    Err(_) => (since, born_held),
                };
                let grew = a.committed.checked_sub(then).filter(|g| *g >= GREW_FROM)?;
                Some(Grown {
                    base: a.base,
                    reserved: a.reserved,
                    committed: a.committed,
                    grew,
                    from,
                    at,
                    since,
                })
            })
            .max_by_key(|g| (g.grew, std::cmp::Reverse(g.base)))
    }

    /// The allocation the scans look at: the one that grew most by the last game's start.
    pub fn grown_most(&self) -> Option<Grown> {
        self.target
    }

    /// What growth can be measured against so far.
    pub fn against(&self) -> Against {
        match (&self.first, self.compared, self.gone) {
            (None, _, _) => Against::NoGame,
            (Some((at, _)), false, _) => Against::OneStart(*at),
            (Some(_), true, Some(start)) => Against::Gone(start),
            (Some((at, _)), true, None) => Against::Starts(*at),
        }
    }
}

/// "the largest allocations 38 of 64 MB (since the windows), 15 of 16 MB (the process heap, since
/// before the windows) and …": committed of reserved, the heap it is, and the reading that first saw
/// it. `None` with none.
pub fn part(shown: &[Shown]) -> Option<String> {
    let each: Vec<String> = shown
        .iter()
        .map(|s| {
            let heap = match s.heap {
                Some(HeapIs::Process) => "the process heap, ".to_string(),
                Some(HeapIs::Other(k)) => format!("heap {k}, "),
                None => String::new(),
            };
            format!("{} of {} MB ({heap}since {})", mb(s.committed), mb(s.reserved), s.since.text())
        })
        .collect();
    let (last, rest) = each.split_last()?;
    Some(if rest.is_empty() {
        format!("the largest allocation {last}")
    } else {
        format!("the largest allocations {} and {last}", rest.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::Memory;
    use crate::walk::{Allocation, HeapIs};
    const MB: u64 = 1 << 20;

    fn a(base: usize, committed: u64, reserved: u64) -> Allocation {
        Allocation { base, committed: committed * MB, reserved: reserved * MB, heap: None }
    }
    /// A reading's allocations, the most committed first, as the walk gives them.
    fn reading(mut found: Vec<Allocation>) -> Memory {
        found.sort_by(|x, y| y.committed.cmp(&x.committed).then(x.base.cmp(&y.base)));
        Memory { found, ..Memory::default() }
    }

    #[test]
    fn each_allocation_keeps_the_reading_that_first_saw_it() {
        let mut allocs = Allocs::default();
        let mut m = reading(vec![a(0x10, 30, 32), a(0x20, 4, 64)]);
        allocs.see(&mut m, ReadAt::Windows);
        assert!(m.found.is_empty(), "taken");
        let mut m = reading(vec![a(0x20, 12, 64), a(0x10, 30, 32), a(0x30, 9, 9)]);
        allocs.see(&mut m, ReadAt::GameStart(3));
        let since: Vec<ReadAt> = m.shown.iter().map(|s| s.since).collect();
        assert_eq!(since, vec![ReadAt::Windows, ReadAt::Windows, ReadAt::GameStart(3)]);
        assert_eq!(
            m.shown[0],
            Shown { committed: 30 * MB, reserved: 32 * MB, heap: None, since: ReadAt::Windows }
        );
        assert_eq!(m.shown[1].committed, 12 * MB);
    }

    #[test]
    fn five_are_shown_of_six() {
        let mut allocs = Allocs::default();
        let mut m = reading((1..=6).map(|i| a(i * 0x10, i as u64, 8)).collect());
        allocs.see(&mut m, ReadAt::Windows);
        assert_eq!(m.shown.len(), SHOWN);
        assert_eq!(m.shown[0].committed, 6 * MB);
    }

    #[test]
    fn a_base_gone_and_made_again_is_new() {
        let mut allocs = Allocs::default();
        allocs.see(&mut reading(vec![a(0x10, 2, 2)]), ReadAt::Windows);
        allocs.see(&mut reading(vec![a(0x20, 2, 2)]), ReadAt::GameStart(1));
        let mut m = reading(vec![a(0x10, 2, 2)]);
        allocs.see(&mut m, ReadAt::GameEnd(1));
        assert_eq!(m.shown[0].since, ReadAt::GameEnd(1));
    }

    #[test]
    fn a_reading_with_no_allocations_changes_nothing() {
        let mut allocs = Allocs::default();
        allocs.see(&mut reading(vec![a(0x10, 2, 2)]), ReadAt::Windows);
        let mut empty = reading(vec![]);
        allocs.see(&mut empty, ReadAt::GameStart(1));
        assert!(empty.shown.is_empty());
        assert_eq!(allocs.against(), Against::NoGame, "no baseline from an empty reading");
        let mut m = reading(vec![a(0x10, 2, 2)]);
        allocs.see(&mut m, ReadAt::GameStart(2));
        assert_eq!(m.shown[0].since, ReadAt::Windows);
        assert_eq!(allocs.against(), Against::OneStart(ReadAt::GameStart(2)));
    }

    #[test]
    fn the_target_is_chosen_at_game_starts_only() {
        let mut allocs = Allocs::default();
        // A grower (0x20), a pool the overlay's buffers fill at a game's end (0x30), a steady one (0x10).
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x20, 4, 64), a(0x30, 2, 32)]), ReadAt::Windows);
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x20, 5, 64), a(0x30, 2, 32)]), ReadAt::GameStart(1));
        assert_eq!((allocs.grown_most(), allocs.against()), (None, Against::OneStart(ReadAt::GameStart(1))));
        // A second after game 1's end: the pool holds 21 MB and a new 21 MB one is up. Neither is picked.
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 7, 64), a(0x30, 21, 32), a(0x40, 21, 21)]),
            ReadAt::AfterEnd(1),
        );
        assert_eq!(allocs.grown_most(), None);
        // Game 2's start: the pool is small again; 0x20 grew 4; 0x50 is new (4 MB when first seen).
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 9, 64), a(0x30, 2, 32), a(0x50, 4, 16)]),
            ReadAt::GameStart(2),
        );
        let target = Grown {
            base: 0x20,
            reserved: 64 * MB,
            committed: 9 * MB,
            grew: 4 * MB,
            from: ReadAt::GameStart(1),
            at: ReadAt::GameStart(2),
            since: ReadAt::Windows,
        };
        assert_eq!(allocs.grown_most(), Some(target));
        assert_eq!(allocs.against(), Against::Starts(ReadAt::GameStart(1)));
        // Its end keeps the target.
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 9, 64), a(0x30, 21, 32), a(0x50, 4, 16)]),
            ReadAt::AfterEnd(2),
        );
        assert_eq!(allocs.grown_most(), Some(target));
        // Game 3's start: 0x50 grew 6 since it was first seen, more than 0x20's 4.
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 9, 64), a(0x30, 2, 32), a(0x50, 10, 16)]),
            ReadAt::GameStart(3),
        );
        let later = allocs.grown_most().expect("a target");
        assert_eq!(
            (later.base, later.grew, later.from, later.since),
            (0x50, 6 * MB, ReadAt::GameStart(2), ReadAt::GameStart(2))
        );
        // Game 4's start: exactly 1 MB grown is enough.
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 6, 64), a(0x30, 2, 32), a(0x50, 4, 16)]),
            ReadAt::GameStart(4),
        );
        assert_eq!(allocs.grown_most().map(|g| (g.base, g.grew)), Some((0x20, MB)));
        // Game 5's start: nothing grew.
        allocs.see(
            &mut reading(vec![a(0x10, 30, 32), a(0x20, 5, 64), a(0x30, 2, 32), a(0x50, 4, 16)]),
            ReadAt::GameStart(5),
        );
        assert_eq!(allocs.grown_most(), None);
        assert_eq!(allocs.against(), Against::Starts(ReadAt::GameStart(1)));
    }

    #[test]
    fn a_base_freed_and_made_again_is_measured_from_its_new_birth() {
        let mut allocs = Allocs::default();
        allocs.see(&mut reading(vec![a(0x30, 2, 32)]), ReadAt::GameStart(1));
        allocs.see(&mut reading(vec![a(0x10, 30, 32)]), ReadAt::AfterEnd(1));
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x30, 21, 32)]), ReadAt::GameStart(2));
        assert_eq!(
            allocs.grown_most(),
            None,
            "0x30 was freed and made again: not +19 MB since game 1's start"
        );
    }

    #[test]
    fn a_target_freed_during_a_game_is_gone_until_the_next_start() {
        let mut allocs = Allocs::default();
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x20, 5, 64)]), ReadAt::GameStart(1));
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x20, 9, 64)]), ReadAt::GameStart(2));
        assert_eq!(allocs.grown_most().map(|g| g.base), Some(0x20));
        allocs.see(&mut reading(vec![a(0x10, 30, 32)]), ReadAt::AfterEnd(2));
        assert_eq!((allocs.grown_most(), allocs.against()), (None, Against::Gone(ReadAt::GameStart(2))));
        allocs.see(&mut reading(vec![]), ReadAt::Idle { minutes: 5, games: 2 });
        assert_eq!(allocs.against(), Against::Gone(ReadAt::GameStart(2)), "an empty reading changes nothing");
        allocs.see(&mut reading(vec![a(0x10, 30, 32), a(0x20, 4, 64)]), ReadAt::GameStart(3));
        assert_eq!((allocs.grown_most(), allocs.against()), (None, Against::Starts(ReadAt::GameStart(1))));
    }

    #[test]
    fn a_game_started_again_tags_births_but_measures_nothing() {
        let mut allocs = Allocs::default();
        allocs.see(&mut reading(vec![a(0x20, 5, 64)]), ReadAt::StartAgain(0));
        assert_eq!(allocs.against(), Against::NoGame, "no baseline from a start again");
        allocs.see(&mut reading(vec![a(0x20, 5, 64)]), ReadAt::GameStart(1));
        // Game 1 started again mid-game, with its in-game buffers up: no target from it.
        let mut m = reading(vec![a(0x20, 9, 64), a(0x30, 21, 32)]);
        allocs.see(&mut m, ReadAt::StartAgain(1));
        assert_eq!((allocs.grown_most(), allocs.against()), (None, Against::OneStart(ReadAt::GameStart(1))));
        assert_eq!(m.shown[0].since, ReadAt::StartAgain(1), "a birth it saw first");
        allocs.see(&mut reading(vec![a(0x20, 7, 64)]), ReadAt::GameStart(2));
        assert_eq!(
            allocs.grown_most().map(|g| (g.base, g.grew, g.from)),
            Some((0x20, 2 * MB, ReadAt::GameStart(1)))
        );
    }

    #[test]
    fn the_part_names_five_with_their_heap_and_birth() {
        let shown = [
            Shown { committed: 38 * MB, reserved: 64 * MB, heap: None, since: ReadAt::Windows },
            Shown {
                committed: 15 * MB,
                reserved: 16 * MB,
                heap: Some(HeapIs::Process),
                since: ReadAt::BeforeWindows,
            },
            Shown {
                committed: 9 * MB,
                reserved: 9 * MB,
                heap: Some(HeapIs::Other(3)),
                since: ReadAt::GameStart(3),
            },
        ];
        assert_eq!(
            part(&shown).unwrap(),
            "the largest allocations 38 of 64 MB (since the windows), 15 of 16 MB (the process heap, since before the windows) and 9 of 9 MB (heap 3, since game 3's start)"
        );
        assert_eq!(part(&shown[..1]).unwrap(), "the largest allocation 38 of 64 MB (since the windows)");
        assert_eq!(part(&[]), None);
    }

    #[test]
    fn every_reading_reads_as_words() {
        let all = [
            (ReadAt::BeforeWindows, "before the windows"),
            (ReadAt::Windows, "the windows"),
            (ReadAt::OcrLibrary, "the OCR library"),
            (ReadAt::GameStart(2), "game 2's start"),
            (ReadAt::ChampSelect(0), "the first champion select"),
            (ReadAt::ChampSelect(4), "the champion select after game 4"),
            (ReadAt::GameEnd(5), "game 5's end"),
            (ReadAt::AfterEnd(5), "a second after game 5's end"),
            (ReadAt::StartAgain(3), "game 3's start again"),
            (ReadAt::Idle { minutes: 60, games: 0 }, "60 min idle before any game"),
            (ReadAt::Idle { minutes: 5, games: 4 }, "5 min idle after game 4"),
        ];
        for (at, text) in all {
            assert_eq!(at.text(), text);
        }
    }
}
