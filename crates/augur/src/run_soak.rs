//! The game loop over ordinary hiccups and long runs: lost sessions, a closed client, a window
//! mode switched mid-game, cards that can't be read or seen, a deleted logs folder, and fifty games
//! in a row. Each test ticks the loop at the times it asks for, as `run` does.

use super::tests::{FakeEnv, logs_dir, ms, pack, read_log};
use super::*;
use crate::watch::tests::{capture_of, line, screen_with_cards};
use augur_core::matcher::Line;
use std::cell::{Cell, RefCell};

/// OCR whose answer the test can change.
struct Lines(RefCell<Vec<Line>>);

impl Ocr for Lines {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
        Some(self.0.borrow().clone())
    }
    fn max_side(&self) -> u32 {
        2600
    }
}

fn three_names() -> Vec<Line> {
    vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]
}

/// `FakeEnv`, counting mouse hook starts and stops and capture calls.
#[derive(Default)]
struct Counted {
    env: FakeEnv,
    hooked: bool,
    starts: usize,
    stops: usize,
    captures: usize,
}

impl Env for Counted {
    fn lockfile(&mut self) -> Option<Lockfile> {
        self.env.lockfile()
    }
    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
        self.env.lcu(lock, path)
    }
    fn live(&mut self, path: &str) -> Result<Response, String> {
        self.env.live(path)
    }
    fn game_window(&mut self) -> Option<Window> {
        self.env.game_window()
    }
    fn capture(&mut self, r: Rect) -> Option<Vec<u8>> {
        self.captures += 1;
        self.env.capture(r)
    }
    fn listen_clicks(&mut self, on: bool) -> bool {
        if on && !self.hooked {
            self.starts += 1;
        } else if !on && self.hooked {
            self.stops += 1;
        }
        self.hooked = on;
        self.env.listen_clicks(on)
    }
    fn clicks(&mut self) -> Vec<(i32, i32)> {
        self.env.clicks()
    }
}

const FRONT: Window = Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: true };

fn lockfile(port: u16) -> Lockfile {
    Lockfile { port, password: "pw".into() }
}

/// In Mayhem game `id` at level 3, in Borderless, with League in front.
fn in_game(env: &mut FakeEnv, id: i64) {
    env.lock = Some(lockfile(50_000));
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.session("InProgress", 2400, id);
    env.level(3);
    env.window = Some(FRONT);
}

/// The match history of game `id`, where you picked `picks`.
fn history(env: &mut FakeEnv, id: i64, picks: &[i64]) {
    let stats: Vec<String> =
        picks.iter().enumerate().map(|(i, p)| format!(r#""playerAugment{}":{p}"#, i + 1)).collect();
    let body = format!(
        r#"{{"participantIdentities":[{{"participantId":3,"player":{{"puuid":"p-me"}}}}],
            "participants":[{{"participantId":3,"stats":{{{}}}}}]}}"#,
        stats.join(",")
    );
    env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
    env.lcu.insert(format!("/lol-match-history/v1/games/{id}"), (200, body));
}

fn cards() -> Vec<u8> {
    capture_of(&screen_with_cards(true)).0
}

fn no_cards() -> Vec<u8> {
    capture_of(&screen_with_cards(false)).0
}

/// Tick at the times the runner asks for (at least 50 ms apart, as `run` sleeps), up to `until`
/// milliseconds after `t0`.
fn run_until(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, until: u64) {
    while *at < until {
        let next = r.tick(e, ms(t0, *at));
        let next = next.saturating_duration_since(t0).as_millis() as u64;
        *at = next.max(*at + 50);
    }
}

fn run_for(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, millis: u64) {
    let until = *at + millis;
    run_until(r, e, t0, at, until);
}

/// Files in `dir` whose names start with `prefix`; none in a missing folder.
fn count(dir: &Path, prefix: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries.filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with(prefix))).count()
}

#[test]
fn three_failed_session_reads_keep_the_game() {
    let dir = logs_dir("flap");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    e.env.clicks = vec![(960, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 2_000);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
    // The client's API stops answering for three polls (6 s) while the game answers.
    let session = e.env.lcu.remove(SESSION).unwrap();
    run_until(&mut r, &mut e, t0, &mut at, 11_500);
    e.env.lcu.insert(SESSION.into(), session);
    run_until(&mut r, &mut e, t0, &mut at, 16_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Mayhem game started").count(), 1, "{augur}");
    assert!(!augur.contains("Game over"), "{augur}");
    assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
    assert_eq!(count(&dir, "game-"), 1);
    assert_eq!(r.status(), Status::InGame);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_closed_client_leaves_the_game_to_the_live_client() {
    let dir = logs_dir("client-gone");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(no_cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 3_000);
    // "Close client during game": the client process and its lockfile go; the game goes on.
    let lock = e.env.lock.take();
    let lcu = std::mem::take(&mut e.env.lcu);
    run_until(&mut r, &mut e, t0, &mut at, 20_000);
    assert_eq!(r.status(), Status::InGame);
    e.env.screen = Some(cards());
    run_until(&mut r, &mut e, t0, &mut at, 21_000);
    assert_eq!(r.status(), Status::ReadingCards);
    e.env.clicks = vec![(960, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 22_000);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 25_000);
    // The game ends: its window and the Live Client go.
    (e.env.live, e.env.window) = (None, None);
    run_until(&mut r, &mut e, t0, &mut at, 35_000);
    assert_eq!(r.status(), Status::WaitingForLeague);
    // The client comes back after the game, and the match history has it.
    (e.env.lock, e.env.lcu) = (lock, lcu);
    e.env.session("EndOfGame", 2400, 77);
    history(&mut e.env, 77, &[2]);
    run_until(&mut r, &mut e, t0, &mut at, 80_000);
    let game = read_log(&dir, "game-");
    for line in [
        "League client closed",
        "Cards: S Mystic Punch | B Sneakerhead | few games Symphony of War",
        "Picked Sneakerhead",
        "Game over. Picks recorded: Sneakerhead",
        "League client found (port 50000)",
        "Pick check, game 77: 1 of 1 picks match",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert_eq!(game.matches("Mayhem game started").count(), 1, "{game}");
    assert_eq!(count(&dir, "game-"), 1);
    assert!(!e.hooked);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn borderless_mid_game_starts_reading() {
    let dir = logs_dir("borderless");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    e.env.screen = Some(no_cards());
    let mut at = 0;
    let settings_reads = |e: &Counted| e.env.asked.iter().filter(|a| *a == GAME_SETTINGS).count();
    run_until(&mut r, &mut e, t0, &mut at, 10_000);
    assert_eq!(r.status(), Status::SetBorderless);
    assert_eq!((e.captures, settings_reads(&e)), (0, 1), "read once at the start; nothing captured");
    // The player follows the advice.
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    run_until(&mut r, &mut e, t0, &mut at, 12_000);
    assert_eq!(r.status(), Status::InGame);
    assert!(e.captures > 0);
    // Read every 10 s only while in Fullscreen.
    run_until(&mut r, &mut e, t0, &mut at, 60_000);
    assert_eq!(settings_reads(&e), 2);
    let game = read_log(&dir, "game-");
    assert_eq!(game.matches("League is in Borderless now").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// OCR that never finds an augment name, counting its calls. It takes small images, so the band
/// it is given is quick to make in a debug build.
struct Blind(Cell<usize>);

impl Ocr for Blind {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
        self.0.set(self.0.get() + 1);
        Some(vec![line("Shop", 0.5)])
    }
    fn max_side(&self) -> u32 {
        64
    }
}

/// Cards up for `millis` at level 3, unread. At each look the title band shows the next of
/// `shades`, as a 60x40 block. Returns the OCR calls.
fn unread_cards_for(dir: &Path, millis: u64, shades: &[u8]) -> usize {
    let ocr = Blind(Cell::new(0));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), dir, t0).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    let (base, w, _) = capture_of(&screen_with_cards(true));
    let screens: Vec<Vec<u8>> = shades
        .iter()
        .map(|&v| {
            let mut screen = base.clone();
            for y in 300..340usize {
                for x in 0..60usize {
                    let i = (y * w as usize + x) * 4;
                    screen[i..i + 3].copy_from_slice(&[v, v, v]);
                }
            }
            screen
        })
        .collect();
    let (mut at, mut looks) = (0, 0);
    while at < millis {
        e.env.screen = Some(screens[looks % screens.len()].clone());
        let next = r.tick(&mut e, ms(t0, at));
        looks += 1;
        at = (next.saturating_duration_since(t0).as_millis() as u64).max(at + 50);
    }
    ocr.0.get()
}

#[test]
fn changing_unread_band_backs_off() {
    let dir = logs_dir("unread");
    let ocr_calls = unread_cards_for(&dir, 60_000, &[0, 255]);
    let unread = read_log(&dir, "augur.log").matches("Cards up but unread").count();
    assert!(ocr_calls <= 60, "{ocr_calls} OCR calls in a minute");
    assert!(unread <= 5, "{unread} lines");
    assert!(count(&dir, "band-") <= 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_saves_five_unread_bands_then_says_so_once_a_minute() {
    let dir = logs_dir("unread-cap");
    // A band unlike the one before at every look, and at every look that reads.
    unread_cards_for(&dir, 120_000, &[0, 128, 255]);
    let augur = read_log(&dir, "augur.log");
    let lines: Vec<&str> = augur.lines().filter(|l| l.contains("Cards up but unread")).collect();
    assert_eq!(count(&dir, "band-"), 5);
    assert_eq!(lines.len(), 6, "five saved, then one a minute:\n{augur}");
    assert_eq!(lines.iter().filter(|l| l.contains(". Saved ")).count(), 5);
    assert!(lines[5].contains("Not saved"), "{}", lines[5]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Cards up with the hook on, then ten minutes of looks that see nothing because of `lose`, then
/// League in front again with the cards. Returns the captures asked for in the ten minutes.
fn ten_minutes_without_a_good_look(name: &str, lose: fn(&mut FakeEnv)) -> usize {
    let dir = logs_dir(name);
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(e.hooked && r.tracker.cards_up(), "{name}");
    lose(&mut e.env);
    let before = e.captures;
    run_for(&mut r, &mut e, t0, &mut at, 5_000);
    assert!(!e.hooked, "{name}: the hook is off within 5 s");
    run_for(&mut r, &mut e, t0, &mut at, 595_000);
    let captures = e.captures - before;
    assert!(!e.hooked, "{name}");
    // The next look that finds the cards turns the hook back on.
    (e.env.screen, e.env.window) = (Some(cards()), Some(FRONT));
    run_for(&mut r, &mut e, t0, &mut at, 2_000);
    assert!(e.hooked && e.starts == 2, "{name}: back on");
    let _ = std::fs::remove_dir_all(&dir);
    captures
}

#[test]
fn no_good_look_drops_the_hook() {
    let failed = ten_minutes_without_a_good_look("no-look-capture", |env| env.screen = None);
    assert!(failed < 500, "{failed} captures in 10 minutes");
    let behind = ten_minutes_without_a_good_look("no-look-behind", |env| {
        env.window = Some(Window { foreground: false, ..FRONT })
    });
    assert_eq!(behind, 0);
}

#[test]
fn deleted_logs_folder_gets_game_logs() {
    let dir = logs_dir("deleted");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert_eq!(count(&dir, "game-"), 1);
    assert!(read_log(&dir, "game-").contains("Mayhem game started"));
    let _ = std::fs::remove_dir_all(&dir);
}
