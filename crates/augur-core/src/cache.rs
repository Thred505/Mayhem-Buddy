//! One capped read and one safe save for every file in the data cache (pack, styles, icons and
//! reasons). A cache is never trusted: it is size-checked before it is read, and written so that a
//! crash or a second Augur process can't leave half a file.

use std::io::Read;
use std::path::Path;

/// A file as a log or an error names it: its name alone, since its folder can carry the account
/// name. A path with no name is written as it is.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Read `path` if it is at most `max` bytes. The size is checked first so an oversized file is
/// never pulled into memory, and the read itself stops at `max + 1` so a file that grows in
/// between can't pass. A missing file is an error whose text says "missing".
pub fn read_capped(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let name = file_name(path);
    let over = || format!("cached {name} is over the {max}-byte cap");
    let file = std::fs::File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("cached {name} is missing"),
        _ => format!("cached {name} can't be read: {e}"),
    })?;
    let len = file.metadata().map_err(|e| format!("cached {name} can't be read: {e}"))?.len();
    if len > max as u64 {
        return Err(over());
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cached {name} can't be read: {e}"))?;
    if bytes.len() > max {
        return Err(over());
    }
    Ok(bytes)
}

/// The temporary's name: the process id keeps two Augur processes apart.
fn temp_name(name: &str) -> String {
    format!("{name}.{}.tmp", std::process::id())
}

/// Write `dir/name` through a temporary file named for this process, so a crash never leaves half
/// a file and two Augur processes never share a temporary. Leftover `{name}.*.tmp` files (and the
/// old fixed `{name}.tmp`) are removed first. The temporary is removed when the write or the
/// rename fails.
pub fn save_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    sweep(dir, name);
    let tmp = dir.join(temp_name(name));
    let saved = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, dir.join(name)));
    if saved.is_err() {
        let _ = std::fs::remove_file(&tmp); // never leave a half-written file behind
    }
    saved.map_err(|e| e.to_string())
}

fn sweep(dir: &Path, name: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let old = format!("{name}.tmp");
    let prefix = format!("{name}.");
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let stale = file == old || (file.starts_with(&prefix) && file.ends_with(".tmp"));
        if stale && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::temp_dir;

    #[test]
    fn a_file_is_named_without_its_folder() {
        assert_eq!(file_name(&std::env::temp_dir().join("logs").join("band-1.png")), "band-1.png");
        // A path with no name is written as it is.
        assert_eq!(file_name(Path::new("..")), "..");
    }

    #[test]
    fn the_temporary_name_has_the_process_id_and_ends_tmp() {
        let n = temp_name("pack.json");
        assert!(n.contains(&std::process::id().to_string()), "{n}");
        assert!(n.starts_with("pack.json.") && n.ends_with(".tmp"), "{n}");
    }

    fn sparse(path: &Path, len: u64) {
        std::fs::File::create(path).unwrap().set_len(len).unwrap();
    }

    fn temps(dir: &Path) -> Vec<String> {
        let names =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|n| n.ends_with(".tmp")).collect()
    }

    #[test]
    fn a_file_one_byte_over_the_cap_is_refused_without_reading() {
        let dir = temp_dir("cache-read-cap");
        let path = dir.join("big.json");
        sparse(&path, 1025);
        let err = read_capped(&path, 1024).unwrap_err();
        assert!(err.contains("cap") && err.contains("1024") && err.contains("big.json"), "{err}");
        sparse(&path, 1024);
        assert_eq!(read_capped(&path, 1024).unwrap().len(), 1024, "exactly at the cap is read");
    }

    #[test]
    fn a_missing_file_says_so() {
        let dir = temp_dir("cache-read-missing");
        assert!(read_capped(&dir.join("none.json"), 10).unwrap_err().contains("missing"));
    }

    #[test]
    fn save_leaves_no_temporary_and_sweeps_stale_ones() {
        let dir = temp_dir("cache-save-sweep");
        std::fs::write(dir.join("pack.json.123.tmp"), b"half").unwrap();
        std::fs::write(dir.join("pack.json.tmp"), b"half").unwrap();
        std::fs::write(dir.join("styles.json.123.tmp"), b"another file's").unwrap();
        save_file(&dir, "pack.json", b"{}").unwrap();
        assert_eq!(std::fs::read(dir.join("pack.json")).unwrap(), b"{}");
        assert_eq!(temps(&dir), vec!["styles.json.123.tmp".to_string()]);
    }

    #[test]
    fn a_failed_save_leaves_no_temporary_file() {
        let dir = temp_dir("cache-save-blocked");
        std::fs::create_dir_all(dir.join("styles.json")).unwrap(); // a folder where the file goes
        assert!(save_file(&dir, "styles.json", b"{}").is_err());
        assert!(temps(&dir).is_empty());
        save_file(&dir, "icons.bin", b"x").unwrap();
        assert_eq!(std::fs::read(dir.join("icons.bin")).unwrap(), b"x");
    }

    #[test]
    fn another_process_mid_write_does_not_break_a_save() {
        let dir = temp_dir("cache-save-interleaved");
        // What a second Augur would leave while it writes: its own temporary, half full.
        std::fs::write(dir.join("pack.json.99999.tmp"), b"{\"half").unwrap();
        save_file(&dir, "pack.json", b"{\"whole\":1}").unwrap();
        assert_eq!(std::fs::read(dir.join("pack.json")).unwrap(), b"{\"whole\":1}");
        assert!(temps(&dir).is_empty());
    }
}
