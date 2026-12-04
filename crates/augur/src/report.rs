//! Words for what the reader saw, and the evidence it keeps.

use augur_core::geometry::band_rows;
use augur_core::pack::DataPack;
use augur_core::reader::Reading;
use std::io::Write;
use std::path::{Path, PathBuf};

/// "BEES!!! · Critical Healing · Overextender (title band)".
pub fn describe(r: &Reading, pack: &DataPack) -> String {
    let names: Vec<&str> =
        r.cards.iter().map(|c| pack.augment(c.id).map_or("?", |a| a.name.as_str())).collect();
    let from = if r.from_band { "title band" } else { "whole capture" };
    format!("{} ({from})", names.join(" · "))
}

/// Save the title band of a capture (BGRA) as `band-<millis>.png` in `dir`, and keep only the
/// newest `keep` of them. Returns the saved path.
pub fn save_band(dir: &Path, bgra: &[u8], w: u32, h: u32, keep: usize) -> Result<PathBuf, String> {
    let (top, rows) = band_rows(h);
    let start = top as usize * w as usize * 4;
    let band = bgra.get(start..start + rows as usize * w as usize * 4).ok_or("capture too small")?;
    let rgba: Vec<u8> = band.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let img = image::RgbaImage::from_raw(w, rows, rgba).ok_or("bad band size")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("band-{}.png", stamp()));
    img.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    keep_newest(dir, "band-", ".png", keep)?;
    Ok(path)
}

/// Delete all but the newest `keep` files in `dir` named `<prefix>…<suffix>`. The names carry a
/// zero-padded time, so the newest sort last.
pub fn keep_newest(dir: &Path, prefix: &str, suffix: &str, keep: usize) -> Result<(), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix))
        })
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for old in &files[..extra] {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Delete every saved title band (`band-*.png`) in `dir`. Returns how many went. A missing folder
/// has none.
pub fn clear_bands(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("band-") && n.ends_with(".png"))
        })
        .filter(|p| std::fs::remove_file(p).is_ok())
        .count()
}

/// Milliseconds since 1970, zero-padded, for file names that sort by time.
pub fn stamp() -> String {
    let millis =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("{millis:015}")
}

/// Writes timestamped lines to a log file, and echoes them to the terminal when asked.
pub struct Log {
    file: std::fs::File,
    echo: bool,
}

impl Log {
    /// `watch.log` in `dir`, appended to and echoed.
    pub fn open(dir: &Path) -> Result<Log, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Log::at(&dir.join("watch.log"), true, true)
    }

    /// The log at `path`: appended to or started fresh, echoed or not.
    pub fn at(path: &Path, append: bool, echo: bool) -> Result<Log, String> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Log { file, echo })
    }

    pub fn say(&mut self, line: &str) {
        let secs =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if self.echo {
            let _ = writeln!(std::io::stdout(), "{line}");
        }
        let _ = writeln!(self.file, "{secs} {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::matcher::Card;

    #[test]
    fn describes_the_cards_in_order() {
        let pack = DataPack::from_json(crate::STARTER).unwrap();
        let card = |id| Card { id, x: 0.0, y: 0.0, h: 0.0 };
        let ids: Vec<i64> = pack.augments.iter().take(2).map(|a| a.id).collect();
        let r = Reading { cards: vec![card(ids[0]), card(ids[1])], from_band: true, ..Default::default() };
        let names = format!("{} · {}", pack.augments[0].name, pack.augments[1].name);
        assert_eq!(describe(&r, &pack), format!("{names} (title band)"));
    }

    #[test]
    fn keeps_only_the_newest_bands() {
        let dir = std::env::temp_dir().join(format!("augur-test-bands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (w, h) = (1536u32, 712u32);
        let bgra = vec![40u8; (w * h * 4) as usize];
        let mut saved = Vec::new();
        for _ in 0..4 {
            saved.push(save_band(&dir, &bgra, w, h, 3).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(left.len(), 3);
        assert!(!saved[0].exists() && saved[3].exists());
        let img = image::open(&saved[3]).unwrap();
        assert_eq!((img.width(), img.height()), (w, band_rows(h).1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clears_every_band_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("augur-test-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["band-001.png", "band-002.png", "game-001.log", "augur.log", "band-notes.txt"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        assert_eq!(clear_bands(&dir), 2);
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["augur.log", "band-notes.txt", "game-001.log"]);
        assert_eq!(clear_bands(&dir), 0);
        assert_eq!(clear_bands(&dir.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_starts_fresh_or_appends() {
        let dir = std::env::temp_dir().join(format!("augur-test-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        Log::at(&path, false, false).unwrap().say("one");
        Log::at(&path, true, false).unwrap().say("two");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(" one\n") && text.ends_with(" two\n"), "{text}");
        Log::at(&path, false, false).unwrap().say("three");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("one") && text.ends_with(" three\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
