//! TEMPORARY: the screenshots for measuring the bench's places. At most one of each a run: the
//! opening card pick in champion select, the bench once you hold a champion (taken again while it
//! fills, so its file has the fullest bench), and a game's first cards. Each is the whole monitor
//! League is on, at its real pixels, in a fixed file in the logs folder; each run starts by deleting
//! the last run's. The game loop only decides, from what its pass read: the copy and the PNG are
//! made on a thread of their own, one shot at a time, and the loop never waits for one. A shot that
//! fails is said in one line and not tried again. Delete this file, `shots/`, `tests/shots.rs` and
//! every line marked "TEMPORARY (shots)" once the places are measured.

use super::{ClientWindow, Env, Runner, Window};
use augur_core::geometry::Rect;
use augur_core::riot;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(all(windows, not(test)))]
mod screen;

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

/// Delete the shots, and the parts, an earlier run left in `dir`: how many went, and the names of
/// those that are still there (held by another program).
pub fn clear_old(dir: &Path) -> (usize, Vec<&'static str>) {
    let (mut removed, mut stayed) = (0, Vec::new());
    for name in KINDS.iter().flat_map(|k| [k.file(), k.part()]) {
        let path = dir.join(name);
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        } else if path.exists() {
            stayed.push(name);
        }
    }
    (removed, stayed)
}

/// The first pass's line: what the start removed, and any earlier shot that stayed, so it isn't
/// taken for this run's.
fn on_line(removed: usize, stayed: &[&str]) -> String {
    let mut line = "Shots: on".to_string();
    if removed > 0 {
        line += &format!("; removed {removed} from the last run");
    }
    if !stayed.is_empty() {
        line += &format!("; couldn't remove the last run's {}", stayed.join(", "));
    }
    line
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
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make the logs folder: {e}"))?;
    to_rgb(&mut bgra, w, h)?;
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

/// The card pick has to have shown this long before its shot: its cards may still be coming in.
/// It lasts 4 to 13 s from the first answer in the field logs.
pub const CARD_PICK_AFTER: Duration = Duration::from_secs(2);
/// A bench that hasn't changed for this long is taken; a full one at once.
pub const BENCH_SETTLE: Duration = Duration::from_secs(2);
/// A shot still saving after this long stops the shots for the run; its line still comes when it
/// ends.
pub const SHOT_TIME: Duration = Duration::from_secs(10);
/// A reason is cut to this many characters in its line.
const WHY_MOST: usize = 200;

/// Copies the whole monitor with the most of a rect on it, on the shot's thread.
pub type Grabber = Arc<dyn Fn(Rect) -> Result<Grab, String> + Send + Sync>;

/// The shots' grabber: the whole-monitor copy, in the app on Windows.
#[cfg(all(windows, not(test)))]
pub fn live() -> Option<Grabber> {
    Some(Arc::new(screen::grab))
}

/// Elsewhere, and in tests, no shots.
#[cfg(not(all(windows, not(test))))]
pub fn live() -> Option<Grabber> {
    None
}

/// What this pass read, for the shots.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moment {
    /// In a Mayhem champion select whose session has answered.
    pub lobby: Option<Lobby>,
    /// The League game window, while the cards are up and in view, League is in front and not in
    /// Fullscreen.
    pub cards: Option<Window>,
    /// The overlay's marks show in captures (`Runner::set_ink_in_captures`).
    pub overlay_in_captures: bool,
}

/// A champion select, for the shots.
#[derive(Clone, Copy, Debug)]
pub struct Lobby {
    /// You hold a champion: the card pick is over.
    pub holding: bool,
    /// The champions on the bench.
    pub bench: usize,
    /// The client window as this pass read it; `None` when it didn't.
    pub client: Option<ClientWindow>,
}

/// A shot that is due: its kind, the League window it's of, what its line says of the moment and
/// the window, and the part of League to give in the shot's own pixels.
struct Due {
    kind: Kind,
    near: Rect,
    what: String,
    inner: (&'static str, Rect),
}

/// A shot being copied and saved on its thread.
struct Running {
    kind: Kind,
    what: String,
    inner: (&'static str, Rect),
    started: Instant,
    handle: JoinHandle<Result<Saved, String>>,
}

/// The shots of this run: which were tried, the one saving, and the champion select they follow.
#[derive(Default)]
pub struct Shots {
    /// `None`: no shots this run.
    grabber: Option<Grabber>,
    /// What the start removed of the last run's shots, and what stayed: said at the first pass.
    cleared: Option<(usize, Vec<&'static str>)>,
    running: Option<Running>,
    card_pick_tried: bool,
    game_cards_tried: bool,
    /// The bench of the last bench shot tried; after one failed, none more.
    bench_tried: Option<usize>,
    bench_failed: bool,
    /// A shot ran past `SHOT_TIME`: none more this run.
    stopped: bool,
    /// Since when this champion select's card pick has shown, and the bench's count since when.
    pick_since: Option<Instant>,
    bench_since: Option<(usize, Instant)>,
}

impl Shots {
    /// The shots of a run whose logs go to `logs`. With a grabber, the last run's shots go first. With
    /// no logs folder, none: a copy would only fail on the folder.
    pub fn new(grabber: Option<Grabber>, logs: &Path) -> Shots {
        let grabber = grabber.filter(|_| logs.is_dir());
        let cleared = grabber.as_ref().map(|_| clear_old(logs));
        Shots { grabber, cleared, ..Shots::default() }
    }

    /// One pass at `now`: the line of a shot that ended, and the next shot started when one is due
    /// and none is saving. Never waits. Its files go in `logs`.
    pub fn pass(&mut self, m: &Moment, env: &mut dyn Env, logs: &Path, now: Instant) -> Vec<String> {
        if self.grabber.is_none() {
            return Vec::new();
        }
        let mut lines = Vec::new();
        if let Some((removed, stayed)) = self.cleared.take() {
            lines.push(on_line(removed, &stayed));
        }
        lines.extend(self.ended(now));
        if self.stopped {
            return lines;
        }
        self.follow(m, now);
        if self.running.is_none()
            && let Some(due) = self.due(m, env, now)
        {
            lines.extend(self.start(due, logs, now));
        }
        lines
    }

    /// The line of the shot saving: once it has ended, or once, when it runs past `SHOT_TIME`.
    fn ended(&mut self, now: Instant) -> Option<String> {
        let running = self.running.as_ref()?;
        if running.handle.is_finished() {
            let running = self.running.take()?;
            let result = running.handle.join().unwrap_or_else(|_| Err("its thread stopped".into()));
            if result.is_err() && running.kind == Kind::Bench {
                self.bench_failed = true;
            }
            return Some(line(running.kind, &running.what, running.inner, result));
        }
        if self.stopped || now.saturating_duration_since(running.started) < SHOT_TIME {
            return None;
        }
        self.stopped = true;
        let file = running.kind.file();
        Some(format!("Shot {file} still saving after {} s: no more shots this run", SHOT_TIME.as_secs()))
    }

    /// Follow the champion select: since when its card pick shows, and its bench's count.
    fn follow(&mut self, m: &Moment, now: Instant) {
        match m.lobby {
            None => (self.pick_since, self.bench_since) = (None, None),
            Some(l) if !l.holding => {
                if self.pick_since.is_none() {
                    self.pick_since = Some(now);
                }
                self.bench_since = None;
            }
            Some(l) => {
                self.pick_since = None;
                if self.bench_since.is_none_or(|(n, _)| n != l.bench) {
                    self.bench_since = Some((l.bench, now));
                }
            }
        }
    }

    /// The shot due now. The client window is read here only on a pass with a champion-select shot
    /// due and no client read.
    fn due(&self, m: &Moment, env: &mut dyn Env, now: Instant) -> Option<Due> {
        if let Some(w) = m.cards.filter(|_| !self.game_cards_tried) {
            let marks = if m.overlay_in_captures { "; the overlay's marks may show" } else { "" };
            let what = format!("first cards; game window {}{marks}", place(w.rect));
            return Some(Due { kind: Kind::GameCards, near: w.rect, what, inner: ("game window", w.rect) });
        }
        let lobby = m.lobby?;
        let (kind, what) = if lobby.holding {
            let (n, since) = self.bench_since?;
            let settled = n >= riot::BENCH_SLOTS || now.saturating_duration_since(since) >= BENCH_SETTLE;
            if self.bench_failed || !settled || self.bench_tried.is_some_and(|tried| n <= tried) {
                return None;
            }
            (Kind::Bench, format!("bench {n}"))
        } else {
            let shown =
                self.pick_since.is_some_and(|since| now.saturating_duration_since(since) >= CARD_PICK_AFTER);
            if self.card_pick_tried || !shown {
                return None;
            }
            (Kind::CardPick, "card pick".to_string())
        };
        let client = lobby.client.or_else(|| env.client_window()).filter(|c| c.foreground && !c.minimized)?;
        let what =
            format!("{what}; client window {}, client area {}", place(client.rect), place(client.area));
        Some(Due { kind, near: client.rect, what, inner: ("client area", client.area) })
    }

    /// Start the shot of the monitor `due.near` is on, on its own thread: tried from here. The line
    /// when the thread can't start.
    fn start(&mut self, due: Due, logs: &Path, now: Instant) -> Option<String> {
        let grabber = self.grabber.clone()?;
        let Due { kind, near, what, inner } = due;
        match kind {
            Kind::CardPick => self.card_pick_tried = true,
            Kind::GameCards => self.game_cards_tried = true,
            Kind::Bench => self.bench_tried = self.bench_since.map(|(n, _)| n),
        }
        let dir = logs.to_path_buf();
        let spawned =
            std::thread::Builder::new().name("shot".into()).spawn(move || save(&dir, kind, grabber(near)?));
        match spawned {
            Ok(handle) => {
                self.running = Some(Running { kind, what, inner, started: now, handle });
                None
            }
            Err(e) => {
                self.bench_failed |= kind == Kind::Bench;
                Some(line(kind, &what, inner, Err(format!("couldn't start its thread: {e}"))))
            }
        }
    }

    /// Wait, at most 5 s, for the shot saving to end, so the next pass says its line.
    #[cfg(test)]
    pub fn settle(&self) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.running.as_ref().is_some_and(|r| !r.handle.is_finished()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// A shot's line in augur.log: where League and the monitor were, the part of League `inner`
/// names in the shot's own pixels, and how long it took; or why it wasn't saved.
fn line(
    kind: Kind,
    what: &str,
    (label, inner): (&'static str, Rect),
    result: Result<Saved, String>,
) -> String {
    match result {
        Ok(s) => {
            let scale = if s.scale > 0.0 { format!("{:.0}%", s.scale * 100.0) } else { "unknown".into() };
            let shifted = Rect { x: inner.x - s.monitor.x, y: inner.y - s.monitor.y, ..inner };
            format!(
                "Shot saved: {} at {}, {what}; monitor {}, scale {scale}; {label} in the shot {}; copy {} ms, \
                 PNG {} ms, {:.1} MB",
                kind.file(),
                s.at,
                place(s.monitor),
                place(shifted),
                s.grab.as_millis(),
                s.save.as_millis(),
                s.bytes as f64 / (1024.0 * 1024.0)
            )
        }
        Err(why) => {
            let why = match why.char_indices().nth(WHY_MOST) {
                Some((at, _)) => format!("{}…", &why[..at]),
                None => why,
            };
            format!("Shot {} not saved ({what}): {why}", kind.file())
        }
    }
}

/// "1024x576 at 448,232".
fn place(r: Rect) -> String {
    format!("{}x{} at {},{}", r.w, r.h, r.x, r.y)
}

/// The champions on a bench, from its raw list: a 0 is an empty slot.
fn bench_count(bench: Option<&riot::Bench>) -> usize {
    match bench {
        Some(riot::Bench::Champions(ids)) => ids.iter().filter(|&&id| id != 0).count(),
        _ => 0,
    }
}

impl<'a> Runner<'a> {
    /// The shots' look at this pass (`Shots::pass`), from what it read; their lines are said.
    /// Once a pass, after its reads and its look.
    pub(super) fn take_shots(&mut self, env: &mut dyn Env, now: Instant) {
        // Only while the last read answered: a 404 mid-select (a dodge the gameflow hasn't caught)
        // leaves a stale champion and no bench.
        let answered = self.bench_read_at.is_some() && self.bench.is_some();
        let lobby = (self.champ_select && answered).then(|| Lobby {
            holding: self.spells_champion.is_some(),
            bench: bench_count(self.bench.as_ref()),
            client: self.client,
        });
        let in_game = self.watcher.game().is_some();
        let cards = self
            .game_window
            .filter(|w| in_game && w.foreground && !self.fullscreen && self.tracker.cards_up());
        let moment = Moment { lobby, cards, overlay_in_captures: self.ink_in_captures };
        for line in self.shots.pass(&moment, env, &self.logs, now) {
            self.say(&line);
        }
    }

    /// Take shots with `grabber`: the tests' own copies of the screen.
    #[cfg(test)]
    pub(super) fn with_grabber(mut self, grabber: Grabber) -> Runner<'a> {
        self.shots = Shots::new(Some(grabber), &self.logs);
        self
    }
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
    fn an_earlier_run_s_shots_are_cleared_and_one_that_stays_is_named() {
        let dir = dir("old");
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["shot-bench.png", "shot-card-pick.part", "augur.log", "band-000000000000001.png"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        // One that can't be deleted (here a folder in its place; on Windows, an editor holding it).
        std::fs::create_dir_all(dir.join("shot-game-cards.png").join("busy")).unwrap();
        assert_eq!(clear_old(&dir), (2, vec!["shot-game-cards.png"]));
        assert_eq!(names(&dir), ["augur.log", "band-000000000000001.png", "shot-game-cards.png"]);
        assert_eq!(clear_old(&dir.join("missing")), (0, vec![]), "no folder, nothing to clear");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_line_says_what_the_start_removed_and_what_stayed() {
        assert_eq!(on_line(0, &[]), "Shots: on");
        assert_eq!(on_line(2, &[]), "Shots: on; removed 2 from the last run");
        assert_eq!(
            on_line(1, &["shot-bench.png", "shot-bench.part"]),
            "Shots: on; removed 1 from the last run; couldn't remove the last run's shot-bench.png, shot-bench.part"
        );
    }

    #[test]
    fn a_bench_counts_its_champions_not_its_empty_slots() {
        assert_eq!(bench_count(Some(&riot::Bench::Champions(vec![10, 0, 1]))), 2);
        assert_eq!(bench_count(Some(&riot::Bench::Off)), 0);
        assert_eq!(bench_count(Some(&riot::Bench::Unread("no benchChampions".into()))), 0);
        assert_eq!(bench_count(None), 0);
    }

    #[test]
    fn a_line_gives_the_client_area_in_the_shot_s_pixels_an_unknown_scale_and_a_cut_reason() {
        // A monitor left of the main one: the shot's pixels start at its corner.
        let saved = Saved {
            monitor: Rect { x: -1920, y: 0, w: 1920, h: 1080 },
            scale: 0.0,
            at: "18:42:07".into(),
            grab: Duration::from_millis(12),
            save: Duration::from_millis(41),
            bytes: 3 * 1024 * 1024 + 200 * 1024,
        };
        let area = ("client area", Rect { x: -1472, y: 232, w: 1024, h: 576 });
        assert_eq!(
            line(Kind::Bench, "bench 7; client window 1024x576 at -1472,232", area, Ok(saved)),
            "Shot saved: shot-bench.png at 18:42:07, bench 7; client window 1024x576 at -1472,232; \
             monitor 1920x1080 at -1920,0, scale unknown; client area in the shot 1024x576 at 448,232; \
             copy 12 ms, PNG 41 ms, 3.2 MB"
        );
        let cut = line(Kind::CardPick, "card pick", area, Err("x".repeat(300)));
        assert_eq!(cut, format!("Shot shot-card-pick.png not saved (card pick): {}…", "x".repeat(200)));
    }
}
