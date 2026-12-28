//! Which DLLs point at memory: the scan behind "Memory holders" and its line, with the reads, the
//! DLL names and the clock given to it (`win::holders` gives Windows' own). It reads the loaded
//! DLLs' written-to data in chunks and counts the 8-byte values that point into the allocation that
//! grew most, and the ones equal to each heap's address. A chunk that can't be read whole is skipped
//! and counted. A line names DLLs by file name only: never a folder, never one named after the
//! Windows user.

use crate::allocs::{Against, Grown};
use crate::resources::{mb, ms};
use crate::walk::HeapIs;
use std::collections::BTreeMap;
use std::time::Duration;

/// One read.
pub const CHUNK: usize = 64 << 10;

/// Where a scan stops: after this much read, or after this long, whichever comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanCaps {
    pub bytes: u64,
    pub time: Duration,
}

impl ScanCaps {
    pub const REAL: ScanCaps = ScanCaps { bytes: 64 << 20, time: Duration::from_millis(30) };
}

impl Default for ScanCaps {
    fn default() -> Self {
        ScanCaps::REAL
    }
}

// Windows' page protections (winnt.h).
const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_WRITECOPY: u32 = 0x08;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
const PAGE_GUARD: u32 = 0x100;

/// Whether a DLL's committed region with protection `protect` is read: written-to data, never a
/// guard page or one with no access.
pub fn scannable(protect: u32) -> bool {
    let data = PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    protect & (PAGE_GUARD | PAGE_NOACCESS) == 0 && protect & data != 0
}

/// An allocation's addresses: from `base`, `len` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub base: usize,
    pub len: u64,
}

impl Span {
    fn holds(&self, v: usize) -> bool {
        v >= self.base && ((v - self.base) as u64) < self.len
    }
}

/// The grown allocation's whole reservation.
pub fn span(g: &Grown) -> Span {
    Span { base: g.base, len: g.reserved }
}

/// How many heaps a scan counts one by one; the rest are counted together.
pub const HEAPS_MOST: usize = 8;

/// The heaps' addresses as a scan compares them: the first `HEAPS_MOST` in a fixed-size list, so the
/// compare for each value unrolls, and the rest together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeapSet {
    /// The first `HEAPS_MOST`; unused places hold 0, which no counted value equals.
    first: [usize; HEAPS_MOST],
    rest: Vec<usize>,
    /// The low bits every heap's address has clear (Windows starts heaps on 64 KiB): a value with
    /// any of them set is no heap's, and isn't compared.
    low: usize,
}

impl HeapSet {
    pub fn new(addrs: &[usize]) -> HeapSet {
        let mut first = [0usize; HEAPS_MOST];
        for (place, &a) in first.iter_mut().zip(addrs) {
            *place = a;
        }
        let all = addrs.iter().fold(0usize, |all, &a| all | a);
        let low = if all == 0 { 0 } else { (1usize << all.trailing_zeros()) - 1 };
        HeapSet { first, rest: addrs.iter().skip(HEAPS_MOST).copied().collect(), low }
    }
}

/// In `chunk`, read from an 8-byte-aligned address: add to `into` the 8-byte values that point into
/// `span`, to `at_heaps[i]` the ones equal to the `i`th of `heaps`' first, and to
/// `at_heaps[HEAPS_MOST]` the ones equal to any of the rest. A tail shorter than 8 bytes is left.
pub fn tally(
    chunk: &[u8],
    span: Option<Span>,
    heaps: &HeapSet,
    into: &mut u32,
    at_heaps: &mut [u32; HEAPS_MOST + 1],
) {
    for word in chunk.chunks_exact(8) {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(word);
        let v = u64::from_le_bytes(bytes) as usize;
        if v < 0x1_0000 {
            continue;
        }
        if span.is_some_and(|s| s.holds(v)) {
            *into += 1;
        }
        if v & heaps.low != 0 {
            continue;
        }
        for (h, n) in heaps.first.iter().zip(at_heaps.iter_mut()) {
            if v == *h {
                *n += 1;
            }
        }
        if !heaps.rest.is_empty() && heaps.rest.contains(&v) {
            at_heaps[HEAPS_MOST] += 1;
        }
    }
}

/// Which cap stopped a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Time,
    Bytes,
}

/// Whether a scan that has read `read` bytes in `took` stops before its next read.
pub fn stop(read: u64, took: Duration, caps: ScanCaps) -> Option<Stop> {
    if read >= caps.bytes {
        Some(Stop::Bytes)
    } else if took >= caps.time {
        Some(Stop::Time)
    } else {
        None
    }
}

/// Whether `name` holds the Windows user name `user`, any case: anywhere for a user name of five
/// letters or more, as a whole word (no letter or digit beside it) for two to four, never for one.
fn holds_user(name: &str, user: &str) -> bool {
    let (name, user) = (name.to_lowercase(), user.trim().to_lowercase());
    let n = user.chars().count();
    if n < 2 {
        return false;
    }
    if n >= 5 {
        return name.contains(&user);
    }
    name.match_indices(&user).any(|(at, _)| {
        let before = name[..at].chars().next_back();
        let after = name[at + user.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// A DLL's file name from its `path`, for a line: never its folder, no control characters, 64
/// characters at most. A name that holds `user` (`holds_user`, checked on the whole name) isn't given.
pub fn dll_name(path: &str, user: Option<&str>) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or("");
    let file: String = file.chars().filter(|c| !c.is_control()).collect();
    let file = file.trim();
    if file.is_empty() {
        return "a DLL with no name".into();
    }
    if user.is_some_and(|u| holds_user(file, u)) {
        return "a DLL named after the user".into();
    }
    file.chars().take(64).collect()
}

/// The two names with the most, each name's counts added up, most first, then by name; none with 0.
pub fn top_two(counts: Vec<(String, u32)>) -> Vec<(String, u32)> {
    let mut by_name: BTreeMap<String, u32> = BTreeMap::new();
    for (name, n) in counts {
        *by_name.entry(name).or_default() += n;
    }
    let mut all: Vec<(String, u32)> = by_name.into_iter().filter(|(_, n)| *n > 0).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all.truncate(2);
    all
}

/// A loaded DLL's written-to region: the DLL (its module's address) and where the region is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanPart {
    pub module: usize,
    pub base: usize,
    pub size: usize,
}

/// What a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holders {
    /// The DLLs with values pointing into the grown allocation (`top_two`).
    pub into: Vec<(String, u32)>,
    /// Each heap, the process heap first, `HEAPS_MOST` at most, and the DLLs holding its address
    /// (`top_two`).
    pub heaps: Vec<(HeapIs, Vec<(String, u32)>)>,
    /// Past `HEAPS_MOST`: how many heaps more, and the DLLs holding any of their addresses.
    pub others: Option<(usize, Vec<(String, u32)>)>,
    /// Bytes read and counted, and bytes there were to read.
    pub read: u64,
    pub total: u64,
    /// Chunks that couldn't be read whole, so weren't counted.
    pub unread: u32,
    pub took: Duration,
    /// The cap it stopped at, if one did, and the caps it ran under.
    pub stopped: Option<Stop>,
    pub caps: ScanCaps,
}

/// Scan `parts` (in address order): count what points into `span` and at each of `heaps` (an
/// address and which heap it is; the process heap is counted first, and past `HEAPS_MOST` the rest
/// together). `read(at, buf)` fills `buf` from address `at` and gives how many
/// bytes it read (`None` when it couldn't); `name(module)` gives a DLL's name for a line (`None`
/// when Windows can't say); `clock()` gives the time since the scan began. Stops at `caps`.
pub fn scan(
    parts: &[ScanPart],
    span: Option<Span>,
    heaps: &[(usize, HeapIs)],
    caps: ScanCaps,
    mut read: impl FnMut(usize, &mut [u8]) -> Option<usize>,
    mut name: impl FnMut(usize) -> Option<String>,
    mut clock: impl FnMut() -> Duration,
) -> Holders {
    let mut heaps = heaps.to_vec();
    heaps.sort_by_key(|&(_, which)| which != HeapIs::Process);
    let addrs: Vec<usize> = heaps.iter().map(|&(at, _)| at).collect();
    let set = HeapSet::new(&addrs);
    let total = parts.iter().map(|p| p.size as u64).sum();
    let mut buf = vec![0u8; CHUNK];
    // Each DLL's counts: its module, values into the span, values at each heap (the rest last).
    let mut tallies: Vec<(usize, u32, [u32; HEAPS_MOST + 1])> = Vec::new();
    let (mut done, mut unread, mut stopped) = (0u64, 0u32, None);
    'parts: for p in parts {
        if tallies.last().is_none_or(|t| t.0 != p.module) {
            tallies.push((p.module, 0, [0; HEAPS_MOST + 1]));
        }
        let Some(t) = tallies.last_mut() else { break };
        let mut off = 0usize;
        while off < p.size {
            if let Some(s) = stop(done, clock(), caps) {
                stopped = Some(s);
                break 'parts;
            }
            let len = CHUNK.min(p.size - off);
            match read(p.base + off, &mut buf[..len]) {
                Some(got) if got == len => {
                    tally(&buf[..len], span, &set, &mut t.1, &mut t.2);
                    done += len as u64;
                }
                _ => unread += 1,
            }
            off += len;
        }
    }
    // Each DLL named once, and only one with something counted.
    let mut names: Vec<(usize, String)> = Vec::new();
    let mut named = |module: usize| -> String {
        if let Some((_, n)) = names.iter().find(|(m, _)| *m == module) {
            return n.clone();
        }
        let n = name(module).unwrap_or_else(|| "a DLL since unloaded".into());
        names.push((module, n.clone()));
        n
    };
    let mut into = Vec::new();
    for t in tallies.iter().filter(|t| t.1 > 0) {
        into.push((named(t.0), t.1));
    }
    let mut holding = |i: usize| {
        let mut list = Vec::new();
        for t in tallies.iter().filter(|t| t.2[i] > 0) {
            list.push((named(t.0), t.2[i]));
        }
        top_two(list)
    };
    let held =
        heaps.iter().take(HEAPS_MOST).enumerate().map(|(i, &(_, which))| (which, holding(i))).collect();
    let more = heaps.len().saturating_sub(HEAPS_MOST);
    let others = (more > 0).then(|| (more, holding(HEAPS_MOST)));
    Holders {
        into: top_two(into),
        heaps: held,
        others,
        read: done,
        total,
        unread,
        took: clock(),
        stopped,
        caps,
    }
}

/// "Memory holders (<when>): the allocation that grew most by game 3's start, 31 of 64 MB (+27 MB
/// since game 1's start; there since the windows), is pointed at from nvoglv64.dll (6) and
/// opengl32.dll (1); the process heap from ntdll.dll (3); heap 2 from no DLL; 21 MB of DLL data read
/// in 14 ms".
pub fn line(when: &str, grown: Option<&Grown>, against: Against, h: &Holders) -> String {
    let from = |list: &[(String, u32)]| {
        if list.is_empty() {
            "no DLL".to_string()
        } else {
            list.iter().map(|(n, c)| format!("{n} ({c})")).collect::<Vec<_>>().join(" and ")
        }
    };
    let mut parts = vec![match (grown, against) {
        (Some(g), _) => format!(
            "the allocation that grew most by {}, {} of {} MB (+{} MB since {}; there since {}), is pointed at from {}",
            g.at.text(),
            mb(g.committed),
            mb(g.reserved),
            mb(g.grew),
            g.from.text(),
            g.since.text(),
            from(&h.into)
        ),
        (None, Against::Starts(first)) => format!("nothing grew by 1 MB or more since {}", first.text()),
        (None, Against::OneStart(first)) => format!("only {} to compare with so far", first.text()),
        (None, Against::NoGame) => "no game yet to compare with".to_string(),
        (None, Against::Gone(start)) => format!("the allocation that grew most by {} is gone", start.text()),
    }];
    for (heap, list) in &h.heaps {
        let name = match heap {
            HeapIs::Process => "the process heap".to_string(),
            HeapIs::Other(k) => format!("heap {k}"),
        };
        parts.push(format!("{name} from {}", from(list)));
    }
    if let Some((more, list)) = &h.others {
        let name = if *more == 1 { "the other heap".to_string() } else { format!("the other {more} heaps") };
        parts.push(format!("{name} from {}", from(list)));
    }
    let mut read = format!("{} MB of DLL data read in {} ms", mb(h.read), ms(h.took));
    if let Some(stop) = h.stopped {
        let cap = match stop {
            Stop::Time => format!("{} ms", h.caps.time.as_millis()),
            Stop::Bytes => format!("{} MB", h.caps.bytes >> 20),
        };
        read += &format!(", stopped at the {cap} cap with {} of {} MB read", mb(h.read), mb(h.total));
    }
    parts.push(read);
    if h.unread > 0 {
        parts.push(format!(
            "{} {} couldn't be read",
            h.unread,
            if h.unread == 1 { "chunk" } else { "chunks" }
        ));
    }
    format!("Memory holders ({when}): {}", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::allocs::{Against, Grown, ReadAt};
    use crate::walk::HeapIs;
    use std::cell::Cell;
    use std::collections::HashMap;
    const MB: u64 = 1 << 20;

    fn words(values: &[u64]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn values_into_the_span_and_equal_to_a_heap_are_counted() {
        let span = Span { base: 0x2000_0000, len: 64 * MB };
        let heaps = [0x10_0000, 0x50_0000];
        let chunk = words(&[
            0,
            0x2000_0000,
            0x23FF_FFFF,
            0x2400_0000,
            0x1FFF_FFFF,
            0x10_0000,
            0x10_0000,
            0x50_0000,
            7,
        ]);
        let heaps = HeapSet::new(&heaps);
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&chunk, Some(span), &heaps, &mut into, &mut at);
        assert_eq!(into, 2, "the first byte and the last byte in, one past and one before out");
        assert_eq!(at, [2, 1, 0, 0, 0, 0, 0, 0, 0]);
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&chunk, None, &heaps, &mut into, &mut at);
        assert_eq!((into, &at[..2]), (0, &[2, 1][..]), "no span: heaps only");
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&chunk[..12], Some(span), &heaps, &mut into, &mut at);
        assert_eq!(into, 0, "a tail under 8 bytes is left");
    }

    #[test]
    fn past_eight_heaps_the_rest_are_counted_together() {
        let addrs: Vec<usize> = (1..=10).map(|k| k * 0x10_0000).collect();
        let heaps = HeapSet::new(&addrs);
        let chunk = words(&[0x10_0000, 0x80_0000, 0x90_0000, 0xA0_0000, 0xA0_0000, 0xB0_0000]);
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&chunk, None, &heaps, &mut into, &mut at);
        assert_eq!(at, [1, 0, 0, 0, 0, 0, 0, 1, 3], "heap 1, heap 8, then heaps 9 and 10 as one");
    }

    #[test]
    fn a_heap_at_an_address_that_isnt_aligned_still_counts() {
        // Windows' heaps start on 64 KiB, but only what the heaps' own addresses share is assumed.
        let heaps = HeapSet::new(&[0x10_0000, 0x20_0008]);
        let chunk = words(&[0x20_0008, 0x10_0000, 0x20_0000, 0x10_0008]);
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&chunk, None, &heaps, &mut into, &mut at);
        assert_eq!(&at[..2], &[1, 1]);
        let rest =
            HeapSet::new(&(1..=9).map(|k| k * 0x10_0000 + if k == 9 { 8 } else { 0 }).collect::<Vec<_>>());
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&words(&[0x90_0008]), None, &rest, &mut into, &mut at);
        assert_eq!(at[HEAPS_MOST], 1, "the rest's addresses set the mask too");
    }

    #[test]
    fn when_every_word_is_a_heap_s_address_every_word_counts() {
        let addrs: Vec<usize> = (1..=10).map(|k| k * 0x10_0000).collect();
        let heaps = HeapSet::new(&addrs);
        let all: Vec<u64> = (0..1000).map(|i| addrs[i % 10] as u64).collect();
        let span = Span { base: 0x10_0000, len: 0x20_0000 };
        let (mut into, mut at) = (0, [0u32; HEAPS_MOST + 1]);
        tally(&words(&all), Some(span), &heaps, &mut into, &mut at);
        assert_eq!(at, [100, 100, 100, 100, 100, 100, 100, 100, 200]);
        assert_eq!(into, 200, "heaps 1 and 2 are in the span too");
    }

    #[test]
    fn the_process_heap_comes_first_and_heaps_past_eight_are_one_count() {
        // Ten heaps; the process heap is the tenth Windows lists.
        let heaps: Vec<(usize, HeapIs)> = (1..=10usize)
            .map(|k| (k * 0x10_0000, if k == 10 { HeapIs::Process } else { HeapIs::Other(k as u8) }))
            .collect();
        let parts = [ScanPart { module: 0xA000, base: 0xA000_0000, size: CHUNK }];
        let starts =
            HashMap::from([(0xA000_0000, vec![0xA0_0000, 0x90_0000, 0x90_0000, 0x80_0000, 0x10_0000])]);
        let read = reader(starts, vec![], vec![]);
        let h = scan(&parts, None, &heaps, ScanCaps::REAL, read, |_| Some("a.dll".into()), clock_at(vec![0]));
        let order: Vec<HeapIs> = h.heaps.iter().map(|x| x.0).collect();
        let mut first = vec![HeapIs::Process];
        first.extend((1..=7).map(HeapIs::Other));
        assert_eq!(order, first);
        assert_eq!((&h.heaps[0].1, &h.heaps[1].1), (&vec![("a.dll".into(), 1)], &vec![("a.dll".into(), 1)]));
        assert_eq!(h.others, Some((2, vec![("a.dll".into(), 3)])), "heaps 8 and 9: one and two");
        let few = scan(
            &parts,
            None,
            &heaps[..3],
            ScanCaps::REAL,
            reader(HashMap::new(), vec![], vec![]),
            |_| None,
            clock_at(vec![0]),
        );
        assert_eq!(few.others, None);
    }

    #[test]
    fn only_written_to_pages_that_can_be_read_are_scanned() {
        for p in [0x04, 0x08, 0x40, 0x80] {
            assert!(scannable(p), "{p:#x}");
        }
        for p in [0x01, 0x02, 0x20, 0x104, 0x108] {
            assert!(!scannable(p), "{p:#x}: read-only, execute-only, no access or a guard page");
        }
    }

    #[test]
    fn the_scan_stops_at_either_cap() {
        let caps = ScanCaps::REAL;
        assert_eq!(stop(0, Duration::ZERO, caps), None);
        assert_eq!(stop(caps.bytes - 1, Duration::ZERO, caps), None);
        assert_eq!(stop(caps.bytes, Duration::ZERO, caps), Some(Stop::Bytes));
        assert_eq!(stop(1, caps.time, caps), Some(Stop::Time));
    }

    #[test]
    fn a_dll_is_named_by_its_file_name_only() {
        assert_eq!(
            dll_name(r"C:\Windows\System32\DriverStore\FileRepository\nv.inf_amd64\nvoglv64.dll", None),
            "nvoglv64.dll"
        );
        assert_eq!(
            dll_name(r"C:\Users\Someone\AppData\Local\Discord\app-1.0\DiscordHook64.dll", Some("Someone")),
            "DiscordHook64.dll"
        );
        assert_eq!(dll_name("/a/b/c.dll", None), "c.dll");
        assert_eq!(dll_name(r"\\?\C:\x\y.dll", None), "y.dll");
        assert_eq!(dll_name(r"C:\x\", None), "a DLL with no name");
        assert_eq!(dll_name("C:\\x\\bad\nname.dll", None), "badname.dll");
        assert_eq!(dll_name(&format!(r"C:\x\{}.dll", "n".repeat(100)), None).chars().count(), 64);
    }

    #[test]
    fn a_dll_named_after_the_user_is_not_named() {
        assert_eq!(dll_name(r"C:\x\someone_tools.dll", Some("Someone")), "a DLL named after the user");
        // Checked before the name is cut to 64 characters.
        let long = format!(r"C:\x\{}someone.dll", "n".repeat(60));
        assert_eq!(dll_name(&long, Some("Someone")), "a DLL named after the user");
        // A short user name counts only as a whole word.
        assert_eq!(dll_name(r"C:\x\user32.dll", Some("user")), "user32.dll");
        assert_eq!(dll_name(r"C:\x\bob_hook.dll", Some("Bob")), "a DLL named after the user");
        assert_eq!(dll_name(r"C:\x\ab.dll", Some("a")), "ab.dll", "one letter is never matched");
    }

    #[test]
    fn two_names_with_the_most_are_kept() {
        let got = top_two(vec![
            ("b.dll".into(), 2),
            ("a.dll".into(), 2),
            ("c.dll".into(), 1),
            ("a.dll".into(), 1),
            ("d.dll".into(), 0),
        ]);
        assert_eq!(got, vec![("a.dll".into(), 3), ("b.dll".into(), 2)]);
        assert!(top_two(vec![("d.dll".into(), 0)]).is_empty());
    }

    /// A fake address space: each chunk's address and the words at its start; every read is whole
    /// unless the address is in `bad` (fails) or `short` (reads 8 bytes less).
    fn reader(
        at_start: HashMap<usize, Vec<u64>>,
        bad: Vec<usize>,
        short: Vec<usize>,
    ) -> impl FnMut(usize, &mut [u8]) -> Option<usize> {
        move |at, buf| {
            buf.fill(0);
            if bad.contains(&at) {
                return None;
            }
            if let Some(values) = at_start.get(&at) {
                let w = words(values);
                buf[..w.len()].copy_from_slice(&w);
            }
            Some(if short.contains(&at) { buf.len() - 8 } else { buf.len() })
        }
    }

    fn clock_at(steps: Vec<u64>) -> impl FnMut() -> Duration {
        let n = Cell::new(0);
        move || {
            let i = n.get();
            n.set(i + 1);
            Duration::from_millis(*steps.get(i).or(steps.last()).unwrap_or(&0))
        }
    }

    const SPAN: Span = Span { base: 0x2000_0000, len: 64 << 20 };
    const HEAP: usize = 0x10_0000;

    #[test]
    fn a_failed_or_short_read_is_skipped_and_counted() {
        let parts = [ScanPart { module: 0xA000, base: 0xA000_0000, size: 3 * CHUNK }];
        let starts =
            HashMap::from([(0xA000_0000, vec![0x2000_0010]), (0xA000_0000 + 2 * CHUNK, vec![0x2000_0020])]);
        let read = reader(starts, vec![0xA000_0000 + CHUNK], vec![0xA000_0000 + 2 * CHUNK]);
        let h =
            scan(&parts, Some(SPAN), &[], ScanCaps::REAL, read, |_| Some("a.dll".into()), clock_at(vec![0]));
        assert_eq!(
            (h.into.clone(), h.read, h.total, h.unread, h.stopped),
            (vec![("a.dll".into(), 1)], CHUNK as u64, 3 * CHUNK as u64, 2, None)
        );
    }

    #[test]
    fn the_time_cap_stops_a_scan_in_the_middle_of_a_part() {
        let parts = [ScanPart { module: 0xA000, base: 0xA000_0000, size: 10 * CHUNK }];
        let read = reader(HashMap::new(), vec![], vec![]);
        let h = scan(
            &parts,
            Some(SPAN),
            &[],
            ScanCaps::REAL,
            read,
            |_| Some("a.dll".into()),
            clock_at(vec![0, 10, 20, 30, 40]),
        );
        assert_eq!((h.read, h.total, h.stopped), (3 * CHUNK as u64, 10 * CHUNK as u64, Some(Stop::Time)));
    }

    #[test]
    fn the_byte_cap_stops_a_scan() {
        let parts = [ScanPart { module: 0xA000, base: 0xA000_0000, size: 5 * CHUNK }];
        let caps = ScanCaps { bytes: 2 * CHUNK as u64, time: Duration::from_secs(1) };
        let h = scan(
            &parts,
            None,
            &[],
            caps,
            reader(HashMap::new(), vec![], vec![]),
            |_| None,
            clock_at(vec![0]),
        );
        assert_eq!((h.read, h.stopped, h.caps), (2 * CHUNK as u64, Some(Stop::Bytes), caps));
    }

    #[test]
    fn a_dll_over_several_parts_counts_as_one_and_is_named_once() {
        let parts = [
            ScanPart { module: 0xA000, base: 0xA000_0000, size: CHUNK },
            ScanPart { module: 0xA000, base: 0xA010_0000, size: CHUNK },
            ScanPart { module: 0xB000, base: 0xB000_0000, size: CHUNK },
        ];
        let starts = HashMap::from([
            (0xA000_0000, vec![0x2000_0010]),
            (0xA010_0000, vec![0x2000_0020, HEAP as u64]),
            (0xB000_0000, vec![HEAP as u64]),
        ]);
        let asked = Cell::new(0);
        let name = |module: usize| {
            asked.set(asked.get() + 1);
            (module == 0xA000).then(|| "a.dll".to_string())
        };
        let heaps = [(HEAP, HeapIs::Process)];
        let h = scan(
            &parts,
            Some(SPAN),
            &heaps,
            ScanCaps::REAL,
            reader(starts, vec![], vec![]),
            name,
            clock_at(vec![0]),
        );
        assert_eq!(h.into, vec![("a.dll".into(), 2)]);
        assert_eq!(
            h.heaps,
            vec![(HeapIs::Process, vec![("a DLL since unloaded".into(), 1), ("a.dll".into(), 1)])]
        );
        assert_eq!(asked.get(), 2, "each DLL's name asked once");
    }

    #[test]
    fn the_line_names_the_grown_one_the_heaps_and_what_was_read() {
        let grown = Grown {
            base: 0x2000_0000,
            reserved: 64 * MB,
            committed: 31 * MB,
            grew: 27 * MB,
            from: ReadAt::GameStart(1),
            at: ReadAt::GameStart(3),
            since: ReadAt::Windows,
        };
        let h = Holders {
            into: vec![("nvoglv64.dll".into(), 6), ("opengl32.dll".into(), 1)],
            heaps: vec![(HeapIs::Process, vec![("ntdll.dll".into(), 3)]), (HeapIs::Other(2), vec![])],
            others: None,
            read: 21 * MB,
            total: 21 * MB,
            unread: 0,
            took: Duration::from_millis(14),
            stopped: None,
            caps: ScanCaps::REAL,
        };
        let first = ReadAt::GameStart(1);
        assert_eq!(
            line("a second after game 3's end", Some(&grown), Against::Starts(first), &h),
            "Memory holders (a second after game 3's end): the allocation that grew most by game 3's start, 31 of 64 MB (+27 MB since game 1's start; there since the windows), is pointed at from nvoglv64.dll (6) and opengl32.dll (1); the process heap from ntdll.dll (3); heap 2 from no DLL; 21 MB of DLL data read in 14 ms"
        );
        let cut =
            Holders { stopped: Some(Stop::Time), read: 12 * MB, total: 40 * MB, unread: 3, ..h.clone() };
        assert!(line("5 min idle after game 4", None, Against::Starts(first), &cut).ends_with(
            "nothing grew by 1 MB or more since game 1's start; the process heap from ntdll.dll (3); heap 2 from no DLL; 12 MB of DLL data read in 14 ms, stopped at the 30 ms cap with 12 of 40 MB read; 3 chunks couldn't be read"
        ));
        let bytes = Holders { stopped: Some(Stop::Bytes), ..h.clone() };
        assert!(
            line("5 min idle before any game", None, Against::NoGame, &bytes)
                .contains(": no game yet to compare with;")
        );
        assert!(
            line("5 min idle before any game", None, Against::NoGame, &bytes)
                .contains(", stopped at the 64 MB cap with 21 of 21 MB read")
        );
        assert!(
            line("a second after game 1's end", None, Against::OneStart(first), &h)
                .contains(": only game 1's start to compare with so far;")
        );
        let gone = Against::Gone(ReadAt::GameStart(3));
        assert!(
            line("a second after game 3's end", None, gone, &h)
                .contains(": the allocation that grew most by game 3's start is gone;")
        );
        let others = Holders { others: Some((2, vec![("a.dll".into(), 3)])), ..h.clone() };
        assert!(
            line("x", None, gone, &others)
                .contains("; heap 2 from no DLL; the other 2 heaps from a.dll (3); 21 MB")
        );
        let other = Holders { others: Some((1, vec![])), ..h.clone() };
        assert!(line("x", None, gone, &other).contains("; the other heap from no DLL; 21 MB"));
    }
}
