//! TEMPORARY: the screenshots for measuring the bench's places (see `Shots`). Delete this file,
//! `shots/`, `tests/shots.rs` and every line marked "TEMPORARY (shots)" once the places are measured.

// Until the game loop takes the shots on Windows (removed with the copy on Windows).
#![allow(dead_code)]

use augur_core::geometry::Rect;
use std::path::Path;
use std::time::{Duration, Instant};

/// The most pixels a shot takes: a 5K monitor's (5120x2880), 59 MB as BGRA.
pub const MAX_PIXELS: i64 = 5120 * 2880;

/// The three shots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Champion select's opening card pick, before you hold a champion.
    CardPick,
    /// The bench, once you hold a champion.
    Bench,
    /// A game's first cards.
    GameCards,
}

const KINDS: [Kind; 3] = [Kind::CardPick, Kind::Bench, Kind::GameCards];

impl Kind {
    /// Its file in the logs folder.
    pub fn file(self) -> &'static str {
        match self {
            Kind::CardPick => "shot-card-pick.png",
            Kind::Bench => "shot-bench.png",
            Kind::GameCards => "shot-game-cards.png",
        }
    }

    /// The name it's written as before it replaces `file`.
    fn part(self) -> &'static str {
        match self {
            Kind::CardPick => "shot-card-pick.part",
            Kind::Bench => "shot-bench.part",
            Kind::GameCards => "shot-game-cards.part",
        }
    }
}

/// Whether `name` is one of the files the shots write: Clear logs deletes them.
pub fn ours(name: &str) -> bool {
    KINDS.iter().any(|k| name == k.file() || name == k.part())
}

/// Delete the shots, and the parts, an earlier run left in `dir`. How many went.
pub fn clear_old(dir: &Path) -> usize {
    KINDS
        .iter()
        .flat_map(|k| [k.file(), k.part()])
        .filter(|name| std::fs::remove_file(dir.join(name)).is_ok())
        .count()
}

/// A monitor a shot can take: not empty, and at most `MAX_PIXELS`.
pub fn fits(m: Rect) -> Result<(), String> {
    if m.w <= 0 || m.h <= 0 {
        return Err(format!("the monitor is {}x{}", m.w, m.h));
    }
    if i64::from(m.w) * i64::from(m.h) > MAX_PIXELS {
        return Err(format!("the monitor is {}x{}, more pixels than 5120x2880", m.w, m.h));
    }
    Ok(())
}

/// A copy of a whole monitor: BGRA rows, top row first; where the monitor is and its scale (1.5 at
/// 150 %; 0 when Windows didn't say); how long the copy took.
pub struct Grab {
    pub bgra: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub monitor: Rect,
    pub scale: f32,
    pub took: Duration,
}

/// A saved shot, for its line: the copy's monitor and scale, the local time its PNG was written
/// ("18:42:07"), how long the copy and the PNG took, and the file's size.
#[derive(Debug)]
pub struct Saved {
    pub monitor: Rect,
    pub scale: f32,
    pub at: String,
    pub grab: Duration,
    pub save: Duration,
    pub bytes: u64,
}

/// Write `grab` as `kind`'s file in `dir`: an RGB PNG with fast compression, written as its part
/// first, which then replaces the file. On a failure the last shot of its kind stays and the part
/// goes.
pub fn save(dir: &Path, kind: Kind, grab: Grab) -> Result<Saved, String> {
    let started = Instant::now();
    let Grab { mut bgra, w, h, monitor, scale, took } = grab;
    to_rgb(&mut bgra, w, h)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make the logs folder: {e}"))?;
    let (part, file) = (dir.join(kind.part()), dir.join(kind.file()));
    // The time is read once the PNG is written: the rename keeps the file's time.
    let written = write_png(&part, &bgra, w, h).map(|()| crate::report::local_time()).and_then(|time| {
        std::fs::rename(&part, &file)
            .map(|()| time)
            .map_err(|e| format!("couldn't replace {}: {e}", kind.file()))
    });
    let (_, _, _, hour, minute, second) = match written {
        Ok(time) => time,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    Ok(Saved {
        monitor,
        scale,
        at: format!("{hour:02}:{minute:02}:{second:02}"),
        grab: took,
        save: started.elapsed(),
        bytes: std::fs::metadata(&file).map_or(0, |m| m.len()),
    })
}

/// BGRA rows into RGB rows, in place: the buffer keeps three of each four bytes, so a shot holds
/// one frame. `Err` when its size isn't `w` by `h`.
fn to_rgb(px: &mut Vec<u8>, w: u32, h: u32) -> Result<(), String> {
    let n = (w as usize).checked_mul(h as usize).filter(|&n| n > 0 && n.checked_mul(4) == Some(px.len()));
    let Some(n) = n else { return Err(format!("the copy is {} bytes, not {w}x{h}", px.len())) };
    for i in 0..n {
        let (b, g, r) = (px[i * 4], px[i * 4 + 1], px[i * 4 + 2]);
        px[i * 3..i * 3 + 3].copy_from_slice(&[r, g, b]);
    }
    px.truncate(n * 3);
    Ok(())
}

fn write_png(path: &Path, rgb: &[u8], w: u32, h: u32) -> Result<(), String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use std::io::Write;
    let name = augur_core::cache::file_name(path);
    let file = std::fs::File::create(path).map_err(|e| format!("couldn't write {name}: {e}"))?;
    let mut out = std::io::BufWriter::new(file);
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| format!("couldn't write {name}: {e}"))?;
    out.flush().map_err(|e| format!("couldn't write {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grab(w: u32, h: u32) -> Grab {
        // BGRA: blue 10, green 20, red 30, and an alpha the screen copy leaves at 0.
        Grab {
            bgra: [10, 20, 30, 0].repeat((w * h) as usize),
            w,
            h,
            monitor: Rect { x: -1920, y: 0, w: 1920, h: 1080 },
            scale: 1.5,
            took: Duration::from_millis(7),
        }
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("augur-test-shots-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_shot_is_an_rgb_png_of_the_copy_under_its_own_name() {
        let dir = dir("saved");
        let saved = save(&dir, Kind::Bench, grab(4, 2)).unwrap();
        let png = image::open(dir.join("shot-bench.png")).unwrap();
        assert_eq!(png.color(), image::ColorType::Rgb8, "no alpha: the copy has none");
        let rgb = png.to_rgb8();
        assert_eq!(rgb.dimensions(), (4, 2));
        assert!(rgb.pixels().all(|p| p.0 == [30, 20, 10]), "BGRA turned into RGB");
        assert_eq!(saved.monitor, Rect { x: -1920, y: 0, w: 1920, h: 1080 });
        assert_eq!((saved.scale, saved.grab), (1.5, Duration::from_millis(7)));
        assert_eq!(saved.bytes, std::fs::metadata(dir.join("shot-bench.png")).unwrap().len());
        let at = saved.at.as_bytes();
        assert!(at.len() == 8 && at[2] == b':' && at[5] == b':', "the time it was written: {}", saved.at);
        assert_eq!(names(&dir), ["shot-bench.png"], "the part became the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_shot_replaces_the_last_one_of_its_kind_and_no_other() {
        let dir = dir("replaced");
        save(&dir, Kind::CardPick, grab(4, 2)).unwrap();
        save(&dir, Kind::Bench, grab(4, 2)).unwrap();
        save(&dir, Kind::Bench, grab(6, 3)).unwrap();
        assert_eq!(image::open(dir.join("shot-bench.png")).unwrap().width(), 6, "the newest");
        assert_eq!(image::open(dir.join("shot-card-pick.png")).unwrap().width(), 4, "untouched");
        assert_eq!(names(&dir), ["shot-bench.png", "shot-card-pick.png"], "the folder never grows");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_save_keeps_the_last_shot_and_leaves_no_part() {
        let dir = dir("failed");
        save(&dir, Kind::GameCards, grab(4, 2)).unwrap();
        // A copy whose size isn't its rows': refused before anything is written.
        let mut short = grab(4, 2);
        short.bgra.truncate(12);
        let err = save(&dir, Kind::GameCards, short).unwrap_err();
        assert_eq!(err, "the copy is 12 bytes, not 4x2");
        assert_eq!(image::open(dir.join("shot-game-cards.png")).unwrap().width(), 4);
        // The file can't be replaced (here a folder in its place; on Windows, a viewer holding it).
        std::fs::remove_file(dir.join("shot-game-cards.png")).unwrap();
        std::fs::create_dir_all(dir.join("shot-game-cards.png").join("busy")).unwrap();
        let err = save(&dir, Kind::GameCards, grab(4, 2)).unwrap_err();
        assert!(err.starts_with("couldn't replace shot-game-cards.png: "), "{err}");
        assert!(!dir.join("shot-game-cards.part").exists(), "the part is removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_into_a_folder_that_can_t_be_made_says_so() {
        let dir = dir("no-folder");
        std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
        std::fs::write(&dir, b"a file where the logs folder goes").unwrap();
        let err = save(&dir, Kind::Bench, grab(4, 2)).unwrap_err();
        assert!(err.starts_with("couldn't make the logs folder: "), "{err}");
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn a_monitor_past_5k_or_empty_is_refused_before_any_copy() {
        assert_eq!(fits(Rect { x: 0, y: 0, w: 1920, h: 1080 }), Ok(()));
        assert_eq!(fits(Rect { x: -5120, y: 0, w: 5120, h: 2880 }), Ok(()));
        assert_eq!(
            fits(Rect { x: 0, y: 0, w: 7680, h: 4320 }),
            Err("the monitor is 7680x4320, more pixels than 5120x2880".into())
        );
        assert_eq!(fits(Rect { x: 0, y: 0, w: 0, h: 1080 }), Err("the monitor is 0x1080".into()));
    }

    const SIX: [&str; 6] = [
        "shot-card-pick.png",
        "shot-bench.png",
        "shot-game-cards.png",
        "shot-card-pick.part",
        "shot-bench.part",
        "shot-game-cards.part",
    ];

    #[test]
    fn the_shots_names_are_ours_exactly_and_clear_logs_deletes_them() {
        assert!(SIX.iter().all(|n| ours(n)));
        for other in ["shot-bench.png.bak", "my-shot-bench.png", "shot-.png", "shot-bench.PNG"] {
            assert!(!ours(other), "{other}");
        }
        let dir = dir("clear");
        std::fs::create_dir_all(&dir).unwrap();
        for n in SIX.iter().chain(&["shot-bench.png.bak"]) {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let cleared = crate::report::clear_logs(&dir, &[]);
        assert_eq!(cleared.files, 6);
        assert_eq!(names(&dir), ["shot-bench.png.bak"], "a name Augur doesn't make stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_earlier_run_s_shots_are_cleared_and_nothing_else() {
        let dir = dir("old");
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["shot-bench.png", "shot-card-pick.part", "augur.log", "band-000000000000001.png"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        assert_eq!(clear_old(&dir), 2);
        assert_eq!(names(&dir), ["augur.log", "band-000000000000001.png"]);
        assert_eq!(clear_old(&dir), 0);
        assert_eq!(clear_old(&dir.join("missing")), 0, "no folder, nothing to clear");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
