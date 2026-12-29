//! What a walk of this process's address space finds, as plain numbers. The Windows walk
//! (`win::memory`) feeds it one region at a time in address order; the tests feed it made-up ones.
//! It gives today's views (private in all, the largest regions, how many are big) and the private
//! allocations, one per reservation, so a reading can tell which block is which.

/// A reservation this big or bigger is followed from reading to reading.
pub const FOLLOWED_FROM: u64 = 1 << 20;
/// At most this many allocations are kept from one walk: the most committed.
pub const KEPT_MOST: usize = 512;

/// What a region belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Free,
    Private,
    Image,
    Mapped,
}

/// Pages with one state, one protection and one allocation, as VirtualQuery gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub base: usize,
    /// Where its allocation (its reservation) starts: 0 for a free region.
    pub alloc: usize,
    pub size: u64,
    pub committed: bool,
    pub kind: Kind,
}

/// Which heap an allocation is, by its base and the process's list of heaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeapIs {
    /// The process heap: Rust's memory, and what "the heap uses" sums up.
    Process,
    /// Another heap, by its place in the list, from 1.
    Other(u8),
}

/// One private reservation: where it starts, how much of it is committed, how much it reserves,
/// and the heap it is, if it is one (its first segment).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub base: usize,
    pub committed: u64,
    pub reserved: u64,
    pub heap: Option<HeapIs>,
}

/// The walk so far.
#[derive(Debug, Default)]
pub struct Walk {
    private: u64,
    largest: Vec<u64>,
    big: u32,
    open: Option<Allocation>,
    found: Vec<Allocation>,
}

/// What a whole walk found.
#[derive(Debug)]
pub struct Walked {
    /// Committed private bytes.
    pub private: u64,
    /// The five largest committed private regions, biggest first.
    pub largest: Vec<u64>,
    /// How many committed private regions are `resources::BIG` or more.
    pub big: u32,
    /// The followed allocations, the most committed first (then by base), `KEPT_MOST` at most.
    pub found: Vec<Allocation>,
}

impl Walk {
    /// The next region, in address order.
    pub fn add(&mut self, r: &Region) {
        if r.committed && r.kind == Kind::Private {
            self.private += r.size;
            if r.size >= crate::resources::BIG {
                self.big += 1;
            }
            let place = self.largest.iter().position(|&b| r.size > b).unwrap_or(self.largest.len());
            if place < 5 {
                self.largest.insert(place, r.size);
                self.largest.truncate(5);
            }
        }
        if r.kind != Kind::Private {
            self.close();
            return;
        }
        if self.open.is_none_or(|a| a.base != r.alloc) {
            self.close();
            self.open = Some(Allocation { base: r.alloc, committed: 0, reserved: 0, heap: None });
        }
        if let Some(a) = self.open.as_mut() {
            a.reserved += r.size;
            if r.committed {
                a.committed += r.size;
            }
        }
    }

    /// The allocation being added up is done: kept if it's followed.
    fn close(&mut self) {
        if let Some(a) = self.open.take()
            && a.reserved >= FOLLOWED_FROM
            && a.committed > 0
        {
            self.found.push(a);
            if self.found.len() >= 2 * KEPT_MOST {
                self.keep_most();
            }
        }
    }

    fn keep_most(&mut self) {
        self.found.sort_by(|a, b| b.committed.cmp(&a.committed).then(a.base.cmp(&b.base)));
        self.found.truncate(KEPT_MOST);
    }

    /// The walk's end. `heaps` is the process's list of heaps and `process` the process heap, both
    /// as addresses: an allocation that starts at one is that heap.
    pub fn finish(mut self, heaps: &[usize], process: Option<usize>) -> Walked {
        self.close();
        self.keep_most();
        for a in &mut self.found {
            a.heap = heap_is(a.base, heaps, process);
        }
        Walked { private: self.private, largest: self.largest, big: self.big, found: self.found }
    }
}

/// One allocation's reads stop past this many regions: a read stays short.
pub const MOST_REGIONS: u32 = 16_384;

/// One allocation, read from its base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocRead {
    /// Its committed private bytes, and all it reserves.
    Held { committed: u64, reserved: u64 },
    /// No allocation starts there now.
    Gone,
    /// More than `MOST_REGIONS` regions: not read to its end.
    TooMany,
}

/// One allocation's committed private bytes and its reservation, from regions fed in address order
/// from its base: the first region must start the allocation, and the first region of another one
/// ends it.
#[derive(Debug)]
pub struct Committed {
    base: usize,
    committed: u64,
    reserved: u64,
    regions: u32,
}

impl Committed {
    pub fn new(base: usize) -> Committed {
        Committed { base, committed: 0, reserved: 0, regions: 0 }
    }

    /// Take `r`; `false` once the allocation has ended (or isn't one), and the walk can stop.
    pub fn add(&mut self, r: &Region) -> bool {
        if r.alloc != self.base || r.kind == Kind::Free || (self.regions == 0 && r.base != self.base) {
            return false;
        }
        self.regions += 1;
        if self.regions > MOST_REGIONS {
            return false;
        }
        self.reserved += r.size;
        if r.committed && r.kind == Kind::Private {
            self.committed += r.size;
        }
        true
    }

    /// What was read: an allocation that runs to the end of the address space, with no region of
    /// another after it, is read all the same.
    pub fn finish(self) -> AllocRead {
        match self.regions {
            0 => AllocRead::Gone,
            n if n > MOST_REGIONS => AllocRead::TooMany,
            _ => AllocRead::Held { committed: self.committed, reserved: self.reserved },
        }
    }
}

/// The heap that starts at `base`, if one does.
pub fn heap_is(base: usize, heaps: &[usize], process: Option<usize>) -> Option<HeapIs> {
    if Some(base) == process {
        return Some(HeapIs::Process);
    }
    heaps.iter().position(|&h| h == base).map(|i| HeapIs::Other(u8::try_from(i + 1).unwrap_or(u8::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB: u64 = 1 << 20;

    fn private(base: usize, alloc: usize, size: u64, committed: bool) -> Region {
        Region { base, alloc, size, committed, kind: Kind::Private }
    }

    #[test]
    fn regions_of_one_allocation_add_up_and_today_s_numbers_stay() {
        let mut w = Walk::default();
        // One reservation: 4 MB committed, 2 MB reserved, 3 MB committed (a decommitted hole between).
        w.add(&private(0x1000_0000, 0x1000_0000, 4 * MB, true));
        w.add(&private(0x1040_0000, 0x1000_0000, 2 * MB, false));
        w.add(&private(0x1060_0000, 0x1000_0000, 3 * MB, true));
        let got = w.finish(&[], None);
        assert_eq!(got.private, 7 * MB);
        assert_eq!(got.largest, vec![4 * MB, 3 * MB], "regions, as today");
        assert_eq!(got.big, 1, "4 MB or more, as today");
        assert_eq!(
            got.found,
            vec![Allocation { base: 0x1000_0000, committed: 7 * MB, reserved: 9 * MB, heap: None }]
        );
    }

    #[test]
    fn an_image_or_a_free_region_ends_an_allocation() {
        let mut w = Walk::default();
        w.add(&private(0x1000_0000, 0x1000_0000, 2 * MB, true));
        w.add(&Region {
            base: 0x1020_0000,
            alloc: 0x1020_0000,
            size: MB,
            committed: true,
            kind: Kind::Image,
        });
        w.add(&private(0x1030_0000, 0x1030_0000, 2 * MB, true));
        w.add(&Region { base: 0x1050_0000, alloc: 0, size: MB, committed: false, kind: Kind::Free });
        w.add(&private(0x1060_0000, 0x1060_0000, 3 * MB, true));
        let got = w.finish(&[], None);
        let bases: Vec<usize> = got.found.iter().map(|a| a.base).collect();
        assert_eq!(bases, vec![0x1060_0000, 0x1000_0000, 0x1030_0000], "most committed first, then by base");
        assert_eq!(got.private, 7 * MB, "the image region isn't private");
    }

    #[test]
    fn small_or_uncommitted_reservations_are_not_followed() {
        let mut w = Walk::default();
        w.add(&private(0x1000_0000, 0x1000_0000, MB - 4096, true));
        w.add(&private(0x2000_0000, 0x2000_0000, 8 * MB, false));
        assert!(w.finish(&[], None).found.is_empty());
    }

    #[test]
    fn a_reservation_of_exactly_1_mb_is_followed() {
        let mut w = Walk::default();
        w.add(&private(0x1000_0000, 0x1000_0000, 4096, true));
        w.add(&private(0x1000_1000, 0x1000_0000, FOLLOWED_FROM - 4096, false));
        assert_eq!(
            w.finish(&[], None).found,
            vec![Allocation { base: 0x1000_0000, committed: 4096, reserved: FOLLOWED_FROM, heap: None }]
        );
    }

    #[test]
    fn the_most_committed_512_are_kept() {
        let mut w = Walk::default();
        for i in 0..1500u64 {
            let base = 0x1_0000_0000 + (i as usize) * 0x40_0000;
            w.add(&private(base, base, MB + i * 4096, true));
        }
        let got = w.finish(&[], None);
        assert_eq!(got.found.len(), KEPT_MOST);
        assert_eq!(got.found[0].committed, MB + 1499 * 4096);
        assert!(got.found.windows(2).all(|p| p[0].committed >= p[1].committed));
    }

    #[test]
    fn the_largest_regions_keep_today_s_order_and_ties() {
        let mut w = Walk::default();
        for (i, size) in [3, 9, 3, 5, 1, 9, 4].into_iter().enumerate() {
            let base = 0x1000_0000 + i * 0x100_0000;
            w.add(&private(base, base, size * MB, true));
        }
        assert_eq!(w.finish(&[], None).largest, vec![9 * MB, 9 * MB, 5 * MB, 4 * MB, 3 * MB]);
    }

    #[test]
    fn heaps_are_named_by_the_list() {
        let heaps = [0x10_0000, 0x20_0000, 0x30_0000];
        assert_eq!(heap_is(0x10_0000, &heaps, Some(0x10_0000)), Some(HeapIs::Process));
        assert_eq!(heap_is(0x30_0000, &heaps, Some(0x10_0000)), Some(HeapIs::Other(3)));
        assert_eq!(heap_is(0x40_0000, &heaps, Some(0x10_0000)), None);
        let mut w = Walk::default();
        w.add(&private(0x30_0000, 0x30_0000, 2 * MB, true));
        assert_eq!(w.finish(&heaps, Some(0x10_0000)).found[0].heap, Some(HeapIs::Other(3)));
    }

    #[test]
    fn committed_sums_one_allocations_private_committed_regions_from_its_base() {
        let r = |base: usize, alloc: usize, size: u64, committed: bool| Region {
            base,
            alloc,
            size,
            committed,
            kind: if alloc == 0 { Kind::Free } else { Kind::Private },
        };
        let mut c = Committed::new(0x1000);
        for region in [
            r(0x1000, 0x1000, 0x3000, true),
            r(0x4000, 0x1000, 0x2000, false),
            r(0x6000, 0x1000, 0x1000, true),
        ] {
            assert!(c.add(&region));
        }
        assert!(!c.add(&r(0x7000, 0x7000, 0x1000, true)), "the next allocation ends it");
        assert_eq!(c.finish(), AllocRead::Held { committed: 0x4000, reserved: 0x6000 });
        // Not an allocation's base (gone, or freed and made again elsewhere).
        let mut gone = Committed::new(0x1000);
        assert!(!gone.add(&r(0x1000, 0, 0x3000, false)));
        assert_eq!(gone.finish(), AllocRead::Gone);
        // Past MOST_REGIONS regions: a read stays short.
        let mut long = Committed::new(0x1000);
        let mut at = 0x1000;
        while long.add(&r(at, 0x1000, 0x1000, true)) {
            at += 0x1000;
        }
        assert_eq!(long.finish(), AllocRead::TooMany);
    }
}
