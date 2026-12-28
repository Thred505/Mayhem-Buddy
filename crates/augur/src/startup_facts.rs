//! Facts said once a run, at startup, about what shares this process: whether the heap's figure
//! counts a large block, the GL driver, and the DLLs from outside Windows (by file name only).

use crate::holders::dll_name;
use crate::resources::ms;
use std::time::Duration;

/// The block the heap check allocates.
pub const CHECK_BLOCK: usize = 2 << 20;
/// How many DLLs a line lists.
pub const OUTSIDE_MOST: usize = 40;

/// The process heap's bytes in use before a `CHECK_BLOCK` allocation, with it, and after it's freed;
/// whether the block was an allocation of its own; and how long the check took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeapCheck {
    pub before: u64,
    pub with: u64,
    pub after: u64,
    pub own: bool,
    pub took: Duration,
}

/// A whole MB, rounded half away from zero, signed.
fn signed_mb(bytes: i64) -> i64 {
    let half = 1i64 << 19;
    (bytes + if bytes >= 0 { half } else { -half }) / (1i64 << 20)
}

/// Whether a block at `at` is an allocation of its own: it starts within 64 KiB of its
/// allocation's base `alloc`, and that base isn't a heap's.
pub fn own_allocation(at: usize, alloc: usize, heaps: &[usize]) -> bool {
    at >= alloc && at - alloc < 0x1_0000 && !heaps.contains(&alloc)
}

/// "Heap check: a 2 MB block shows in the heap's figure (+2 MB in use, +0 MB once freed); it is an
/// allocation of its own; checked in 1 ms".
pub fn heap_check_line(c: &HeapCheck) -> String {
    let grew = c.with as i64 - c.before as i64;
    let figure = if grew >= (CHECK_BLOCK as i64) * 3 / 4 {
        format!(
            "shows in the heap's figure ({:+} MB in use, {:+} MB once freed)",
            signed_mb(grew),
            signed_mb(c.after as i64 - c.before as i64)
        )
    } else {
        format!(
            "doesn't show in the heap's figure ({:+} MB in use), so the heap's large blocks show only in the walk",
            signed_mb(grew)
        )
    };
    let own = if c.own { "it is an allocation of its own" } else { "it sits inside a heap's segment" };
    format!("Heap check: a {} MB block {figure}; {own}; checked in {} ms", CHECK_BLOCK >> 20, ms(c.took))
}

/// A path as compared: lower case, backslashes, no `\\?\` in front.
fn plain(path: &str) -> String {
    let p = path.replace('/', "\\").to_lowercase();
    p.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(p)
}

/// Whether the DLL at `path` comes from outside Windows: not under `windows` (the Windows folder), or
/// in its driver store (where GPU drivers are); never this exe (`own`).
pub fn from_outside(path: &str, windows: &str, own: &str) -> bool {
    let (p, own) = (plain(path), plain(own));
    if p == own {
        return false;
    }
    let win = format!("{}\\", plain(windows).trim_end_matches('\\'));
    !p.starts_with(&win) || p.starts_with(&format!("{win}system32\\driverstore\\"))
}

/// "<head>: a.dll, b.dll; listed in 3 ms", `OUTSIDE_MOST` at most and "and N more"; "<head>: none; …".
pub fn outside_line(head: &str, names: &[String], took: Duration) -> String {
    let listed = if names.is_empty() {
        "none".to_string()
    } else {
        let shown = names.iter().take(OUTSIDE_MOST).cloned().collect::<Vec<_>>().join(", ");
        match names.len().saturating_sub(OUTSIDE_MOST) {
            0 => shown,
            more => format!("{shown} and {more} more"),
        }
    };
    format!("{head}: {listed}; listed in {} ms", ms(took))
}

/// One of the GL strings, for a line: control characters as spaces, trimmed, 120 characters at most,
/// "unknown" when empty.
fn gl_text(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s: String = s.trim().chars().take(120).collect();
    if s.is_empty() { "unknown".into() } else { s }
}

/// "GL: <vendor>; <renderer>; <version>".
pub fn gl_line(vendor: &str, renderer: &str, version: &str) -> String {
    format!("GL: {}; {}; {}", gl_text(vendor), gl_text(renderer), gl_text(version))
}

/// The Windows folder from a buffer Windows filled with `n` characters: `None` when the call failed
/// (0), the buffer was too small (more than its length: then nothing is filled), or it holds no name.
/// Without it, every DLL would look like one from outside Windows.
pub fn windows_folder(buf: &[u16], n: usize) -> Option<String> {
    let name = String::from_utf16_lossy(buf.get(..n)?);
    let name = name.trim_matches(char::from(0)).trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The file names of `paths` that come from outside Windows (`from_outside`), sorted, each once.
pub fn outside_names(paths: &[String], windows: &str, own: &str, user: Option<&str>) -> Vec<String> {
    let mut names: Vec<String> =
        paths.iter().filter(|p| from_outside(p, windows, own)).map(|p| dll_name(p, user)).collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    const MB: u64 = 1 << 20;

    #[test]
    fn the_heap_check_says_whether_a_large_block_counts() {
        let took = Duration::from_micros(1400);
        let counted = HeapCheck { before: 10 * MB, with: 12 * MB, after: 10 * MB, own: true, took };
        assert_eq!(
            heap_check_line(&counted),
            "Heap check: a 2 MB block shows in the heap's figure (+2 MB in use, +0 MB once freed); it is an allocation of its own; checked in 1 ms"
        );
        let not = HeapCheck { before: 10 * MB, with: 10 * MB + 4096, after: 10 * MB, own: true, took };
        assert_eq!(
            heap_check_line(&not),
            "Heap check: a 2 MB block doesn't show in the heap's figure (+0 MB in use), so the heap's large blocks show only in the walk; it is an allocation of its own; checked in 1 ms"
        );
        let inside = HeapCheck { own: false, ..counted };
        assert!(heap_check_line(&inside).ends_with("it sits inside a heap's segment; checked in 1 ms"));
        let fell = HeapCheck { before: 10 * MB, with: 9 * MB, after: 9 * MB, own: true, took };
        assert!(heap_check_line(&fell).contains("(-1 MB in use)"));
    }

    #[test]
    fn a_block_is_its_own_allocation_only_just_past_its_base_and_not_a_heap() {
        assert!(own_allocation(0x2000_0040, 0x2000_0000, &[0x10_0000]));
        assert!(!own_allocation(0x2001_0000, 0x2000_0000, &[]), "64 KiB in: inside something bigger");
        assert!(!own_allocation(0x2000_0040, 0x2000_0000, &[0x2000_0000]), "a heap's first segment");
        assert!(!own_allocation(0x1000, 0x2000_0000, &[]));
    }

    #[test]
    fn outside_means_not_under_windows_or_in_its_driver_store_and_not_this_exe() {
        let (win, own) = (r"C:\Windows", r"C:\Games\Augur\augur-app.exe");
        assert!(!from_outside(r"C:\WINDOWS\System32\kernel32.dll", win, own));
        assert!(from_outside(r"C:\Windows\System32\DriverStore\FileRepository\nv\nvoglv64.dll", win, own));
        assert!(from_outside(r"C:\Program Files\RTSS\RTSSHooks64.dll", win, own));
        assert!(!from_outside(r"C:\Games\Augur\augur-app.exe", win, own));
        assert!(!from_outside(r"\\?\C:\Windows\System32\ntdll.dll", win, own));
        assert!(!from_outside(r"C:\Windows\System32\x.dll", r"C:\Windows\", own), "a trailing backslash");
    }

    #[test]
    fn the_outside_line_lists_forty_at_most() {
        let took = Duration::from_millis(3);
        assert_eq!(
            outside_line("DLLs from outside Windows", &[], took),
            "DLLs from outside Windows: none; listed in 3 ms"
        );
        let names: Vec<String> = (0..42).map(|i| format!("d{i}.dll")).collect();
        let line = outside_line("DLLs from outside Windows", &names, took);
        assert!(line.starts_with("DLLs from outside Windows: d0.dll, d1.dll"));
        assert!(line.ends_with("d39.dll and 2 more; listed in 3 ms"), "{line}");
    }

    #[test]
    fn the_gl_line_is_cleaned_and_cut() {
        assert_eq!(
            gl_line("NVIDIA Corporation", "NVIDIA GeForce RTX 3060/PCIe/SSE2", "4.6.0 NVIDIA 566.36"),
            "GL: NVIDIA Corporation; NVIDIA GeForce RTX 3060/PCIe/SSE2; 4.6.0 NVIDIA 566.36"
        );
        assert_eq!(gl_line("", " x\ny ", &"v".repeat(300)), format!("GL: unknown; x y; {}", "v".repeat(120)));
    }

    #[test]
    fn the_windows_folder_is_only_what_windows_filled() {
        let mut buf = [0u16; 16];
        for (b, c) in buf.iter_mut().zip("C:\\Windows".encode_utf16()) {
            *b = c;
        }
        assert_eq!(windows_folder(&buf, 10).as_deref(), Some("C:\\Windows"));
        assert_eq!(windows_folder(&buf, 0), None, "the call failed");
        assert_eq!(windows_folder(&buf, 17), None, "the buffer was too small: nothing filled");
        assert_eq!(windows_folder(&[0u16; 4], 3), None, "nothing but NULs");
    }

    #[test]
    fn outside_names_are_file_names_sorted_once() {
        let paths = vec![
            r"C:\Program Files\B\b.dll".to_string(),
            r"C:\Windows\System32\k.dll".to_string(),
            r"D:\A\a.dll".to_string(),
            r"E:\A\a.dll".to_string(),
        ];
        assert_eq!(outside_names(&paths, r"C:\Windows", r"C:\x.exe", None), vec!["a.dll", "b.dll"]);
    }
}
