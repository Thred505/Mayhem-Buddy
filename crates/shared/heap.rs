//! Tests only: the system allocator, counting per thread the bytes allocated and the bytes held. A
//! test reads its own thread's counts, whatever other tests do meanwhile; the app's soaks run the game
//! loop on a thread of their own for that. augur-core's and the app's tests include this file with
//! `#[path]`, so each test binary has its own counting allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
    static MADE: Cell<usize> = const { Cell::new(0) };
}

/// `bytes` more (or, when negative, fewer) held on this thread. A thread being torn down counts
/// nothing.
fn count(bytes: isize) {
    let _ = HELD.try_with(|h| h.set(h.get() + bytes));
    if bytes > 0 {
        let _ = MADE.try_with(|m| m.set(m.get() + bytes.unsigned_abs()));
    }
}

// SAFETY (whole impl): every call is forwarded unchanged to `System`, which upholds the
// `GlobalAlloc` contract; the counts are thread-locals with no destructor, so they never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout goes straight to the system allocator.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            count(layout.size() as isize);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as `alloc`.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            count(layout.size() as isize);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        // SAFETY: `p` and `layout` come from the caller, who got them from this allocator.
        unsafe { System.dealloc(p, layout) };
        count(-(layout.size() as isize));
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: `p`, `layout` and `size` come from the caller, who got `p` from this allocator.
        let moved = unsafe { System.realloc(p, layout, size) };
        if !moved.is_null() {
            count(-(layout.size() as isize));
            count(size as isize);
        }
        moved
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The bytes this thread has allocated so far.
pub fn made() -> usize {
    MADE.with(Cell::get)
}

/// The bytes this thread holds now: allocated here and not yet freed.
pub fn live() -> isize {
    HELD.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_follow_this_thread_s_allocations() {
        let (made_before, live_before) = (made(), live());
        let v = std::hint::black_box(vec![1u8; 1 << 20]);
        assert!(made() - made_before >= 1 << 20);
        assert!(live() - live_before >= 1 << 20);
        drop(v);
        assert!(live() - live_before < 1 << 10, "freed");
    }
}
