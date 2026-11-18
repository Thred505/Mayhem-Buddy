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
    let millis =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let path = dir.join(format!("band-{millis:015}.png"));
    img.save(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bands: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("band-") && n.ends_with(".png"))
        })
        .collect();
    bands.sort();
    let extra = bands.len().saturating_sub(keep);
    for old in &bands[..extra] {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// Appends timestamped lines to `watch.log` and echoes them to the terminal.
pub struct Log {
    file: std::fs::File,
}

impl Log {
    pub fn open(dir: &Path) -> Result<Log, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join("watch.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Log { file })
    }

    pub fn say(&mut self, line: &str) {
        let secs =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(std::io::stdout(), "{line}");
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
}
