//! The GL driver's arena, followed through the game loop: picked at the windows' reading, read at
//! the loop's own ticks as the windows work, and said at each game's start and end and each idle
//! mark.

use super::*;
use crate::counts::Counts;
use crate::walk::{AllocRead, Allocation};

const MB: u64 = 1 << 20;
const KB: u64 = 1 << 10;

fn arena(committed: u64) -> Option<AllocRead> {
    Some(AllocRead::Held { committed, reserved: 1024 * MB })
}

/// What the windows' reading holds: the driver's 1024 MB arena, 31 MB committed.
fn with_windows() -> Memory {
    Memory {
        private: 56 * MB,
        found: vec![Allocation { base: 0x1000, committed: 31 * MB, reserved: 1024 * MB, heap: None }],
        read: Duration::from_millis(3),
        ..Memory::default()
    }
}

fn gl_env() -> FakeEnv {
    FakeEnv {
        lock: Some(lock()),
        resources: Some(Resources { private: 92 * MB, private_most: 140 * MB, ..Resources::default() }),
        memory: Some(Memory { private: 80 * MB, read: Duration::from_millis(7), ..Memory::default() }),
        trim: Some(Duration::from_millis(1)),
        counts: Some(Counts::default()),
        arena: arena(31 * MB),
        ..FakeEnv::default()
    }
}

/// The Runner as app_loop leaves it at startup: the windows' reading seen.
fn started<'a>(ocr: &'a FakeOcr, dir: &Path, t0: Instant) -> Runner<'a> {
    let mut r = Runner::new(ocr, pack(), dir, t0);
    r.see_memory(&mut with_windows(), ReadAt::Windows);
    r
}

fn gl_lines(dir: &Path) -> Vec<String> {
    let augur = read_log(dir, "augur.log");
    augur.lines().filter_map(|l| l.find("GL driver memory").map(|at| l[at..].to_string())).collect()
}

/// The line after the first one holding `after`, from its text on.
fn line_after(dir: &Path, after: &str) -> String {
    let augur = read_log(dir, "augur.log");
    let lines: Vec<&str> = augur.lines().collect();
    let i =
        lines.iter().position(|l| l.contains(after)).unwrap_or_else(|| panic!("no {after:?} in\n{augur}"));
    lines.get(i + 1).map(|l| l.get(20..).unwrap_or(l).to_string()).unwrap_or_default()
}

fn work(env: &mut FakeEnv, windows: u64, passes: u64, grew: u64) {
    let c = env.counts.as_mut().expect("counts");
    (c.windows, c.passes) = (c.windows + windows, c.passes + passes);
    if let Some(AllocRead::Held { committed, .. }) = env.arena.as_mut() {
        *committed += grew;
    }
}

#[test]
fn the_windows_reading_names_the_followed_arena_once() {
    let dir = logs_dir("gl-chosen");
    let ocr = FakeOcr(Some(vec![]));
    let mut r = started(&ocr, &dir, Instant::now());
    r.see_memory(&mut with_windows(), ReadAt::Windows);
    let mut env = gl_env();
    tick_at(&mut r, &mut env, Instant::now());
    let said =
        "GL driver memory: followed in the 1024 MB allocation that came with the windows (31.0 MB committed)";
    assert_eq!(gl_lines(&dir), [said]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Champion select makes a window and grows the arena 512 KB; the game draws 100 passes and grows it
/// 1600 KB, 16 KB each.
fn a_champion_select_and_a_game(r: &mut Runner, env: &mut FakeEnv, t0: Instant) {
    env.session("ChampSelect", 2400, 0);
    tick_until(r, env, t0, 0, 3_000);
    work(env, 1, 10, 512 * KB);
    tick_until(r, env, t0, 3_000, 6_000);
    env.session("InProgress", 2400, 77);
    tick_until(r, env, t0, 6_000, 8_000);
    let mut at = 8_000;
    for _ in 0..20 {
        work(env, 0, 5, 80 * KB);
        tick_until(r, env, t0, at, at + 2_000);
        at += 2_000;
    }
    env.session("EndOfGame", 2400, 77);
    tick_until(r, env, t0, at, at + 4_000);
}

#[test]
fn a_game_says_its_gl_line_at_its_start_and_its_end() {
    let dir = logs_dir("gl-game");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    a_champion_select_and_a_game(&mut r, &mut env, t0);
    let start = line_after(&dir, "Memory at the game's start");
    assert!(start.starts_with("GL driver memory, before game 1: +512 KB, 31.5 of 1024 MB now; "), "{start}");
    assert!(start.contains("with windows made +512 KB (1 in "), "{start}");
    let end = line_after(&dir, "Memory after the trim");
    assert!(end.starts_with("GL driver memory, game 1: +1600 KB, 33.1 of 1024 MB now; "), "{end}");
    assert!(end.contains("with passes alone +1600 KB (100 passes in "), "{end}");
    assert!(end.contains(", +16 KB each)"), "{end}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_with_no_resources_still_says_its_gl_lines() {
    let dir = logs_dir("gl-no-resources");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = FakeEnv { resources: None, memory: None, ..gl_env() };
    a_champion_select_and_a_game(&mut r, &mut env, t0);
    let spans: Vec<String> =
        gl_lines(&dir).iter().skip(1).filter_map(|l| Some(l.split(':').next()?.to_string())).collect();
    assert_eq!(spans, ["GL driver memory, before game 1", "GL driver memory, game 1"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_started_again_says_before_game_n_again() {
    let dir = logs_dir("gl-again");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    // The lobby first: the first read only sets where counting starts.
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 2_000, 4_000);
    // The session lost for three reads, then back with the same id: the game starts again.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 4_000, 11_000);
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 11_000, 13_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 13_000, 16_000);
    let spans: Vec<String> =
        gl_lines(&dir).iter().skip(1).filter_map(|l| Some(l.split(':').next()?.to_string())).collect();
    assert_eq!(
        spans,
        [
            "GL driver memory, before game 1",
            "GL driver memory, game 1",
            "GL driver memory, before game 1 again",
            "GL driver memory, game 1"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_idle_mark_says_the_gl_line_after_its_idle_line() {
    let dir = logs_dir("gl-idle");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 5 * 60_000 + 3_000);
    let after = line_after(&dir, "Idle for 5 min");
    assert!(
        after.starts_with("GL driver memory, idle to 5 min before any game: +0 KB, 31.0 of 1024 MB now; "),
        "{after}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_idle_mark_after_a_game_names_the_game() {
    let dir = logs_dir("gl-idle-after");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    a_champion_select_and_a_game(&mut r, &mut env, t0);
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 52_000, 52_000 + 5 * 60_000 + 3_000);
    let after = line_after(&dir, "Idle for 5 min");
    assert!(
        after.starts_with("GL driver memory, idle to 5 min after game 1: +0 KB, 33.1 of 1024 MB now; "),
        "{after}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_arena_no_gl_line_and_no_reads() {
    let not = "GL driver memory: not followed (no allocation of 128 MB or more came with the windows)";
    // None of 128 MB or more; then the arena, but already there before the windows.
    let small = Memory {
        found: vec![Allocation { base: 0x1000, committed: 31 * MB, reserved: 64 * MB, heap: None }],
        ..with_windows()
    };
    for before in [false, true] {
        let dir = logs_dir("gl-none");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        if before {
            r.see_memory(&mut with_windows(), ReadAt::BeforeWindows);
            r.see_memory(&mut with_windows(), ReadAt::Windows);
        } else {
            r.see_memory(&mut small.clone(), ReadAt::Windows);
        }
        let mut env = gl_env();
        a_champion_select_and_a_game(&mut r, &mut env, t0);
        assert_eq!(gl_lines(&dir), [not], "before the windows: {before}");
        assert_eq!((env.arena_reads, env.overlay_reads), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn reads_follow_the_windows_work_not_requests() {
    let dir = logs_dir("gl-cadence");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    env.session("Lobby", 2400, 0);
    let mut at = 0;
    let mut run = |r: &mut Runner, env: &mut FakeEnv, millis: u64, step: &dyn Fn(&mut FakeEnv)| {
        let before = env.arena_reads;
        for _ in 0..millis / 100 {
            step(env);
            tick_at(r, env, ms(t0, at));
            at += 100;
        }
        env.arena_reads - before
    };
    // Idle in the lobby, with requests going on: the first read, then one at 30 s.
    let talked = run(&mut r, &mut env, 60_000, &|e| e.counts.as_mut().unwrap().connections += 1);
    assert!((2..=3).contains(&talked), "{talked} reads while only requests moved");
    // Passes every tick: a read a second.
    let drawn = run(&mut r, &mut env, 10_000, &|e| work(e, 0, 1, 0));
    assert!((9..=11).contains(&drawn), "{drawn} reads with passes every tick");
    // Champion select, nothing drawn: a read every 2 s, once the loop sees it.
    env.session("ChampSelect", 2400, 0);
    run(&mut r, &mut env, 3_000, &|_| {});
    let busy = run(&mut r, &mut env, 10_000, &|_| {});
    assert!((4..=6).contains(&busy), "{busy} reads in champion select");
    // The overlay is looked at with each read and at no other tick.
    assert_eq!(env.overlay_reads, env.arena_reads);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_gone_arena_says_so_once() {
    let dir = logs_dir("gl-gone");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 1_000);
    assert_eq!(env.arena_reads, 1, "the first read");
    env.arena = Some(AllocRead::Gone);
    tick_until(&mut r, &mut env, t0, 1_000, 120_000);
    assert_eq!(env.arena_reads, 2, "one more, then none");
    let gone = gl_lines(&dir).into_iter().filter(|l| l == crate::gl_mem::GONE_LINE).count();
    assert_eq!(gone, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

fn grow(env: &mut FakeEnv, kb: u64) {
    if let Some(AllocRead::Held { committed, .. }) = env.arena.as_mut() {
        *committed += kb * KB;
    }
}

/// A part of a GL line's nothing-drawn time, after `name`: its KB and its time in seconds.
fn part(line: &str, name: &str) -> (i64, f64) {
    let at = line.find(name).unwrap_or_else(|| panic!("no {name:?} in {line}")) + name.len();
    let rest = &line[at..];
    let kb = rest[..rest.find(" KB").expect("KB")].parse().expect("a signed KB figure");
    let span = &rest[rest.find('(').expect("(") + 1..rest.find(')').expect(")")];
    let secs = match span.strip_suffix(" min") {
        Some(min) => min.parse::<f64>().expect("minutes") * 60.0,
        None => span.strip_suffix(" s").expect("seconds").parse().expect("seconds"),
    };
    (kb, secs)
}

/// A champion select to 3 s, then a game from 3 s to `quiet_to` with nothing drawn but what `inside`
/// does from 20 s on, and the game's end: the game's GL line.
fn a_quiet_game(name: &str, quiet_to: u64, inside: &dyn Fn(&mut Runner, &mut FakeEnv, Instant)) -> String {
    let dir = logs_dir(name);
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = started(&ocr, &dir, t0);
    let mut env = gl_env();
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 3_000, 20_000);
    inside(&mut r, &mut env, t0);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, quiet_to, quiet_to + 4_000);
    let end = line_after(&dir, "Memory after the trim");
    let _ = std::fs::remove_dir_all(&dir);
    end
}

#[test]
fn a_game_shown_for_part_of_its_time_says_it_on_its_gl_line() {
    // A minute with the overlay not known (+64 KB), a minute shown (+128 KB), a minute hidden.
    let end = a_quiet_game("gl-shown", 200_000, &|r, env, t0| {
        env.overlay_shown = None;
        grow(env, 64);
        tick_until(r, env, t0, 20_000, 80_000);
        env.overlay_shown = Some(true);
        tick_until(r, env, t0, 80_000, 81_000);
        grow(env, 128);
        tick_until(r, env, t0, 81_000, 140_000);
        env.overlay_shown = Some(false);
        tick_until(r, env, t0, 140_000, 200_000);
    });
    assert!(end.contains("with nothing drawn +192 KB ("), "{end}");
    let (kb, secs) = part(&end, "with the overlay shown ");
    assert_eq!(kb, 128, "not known counts as hidden: {end}");
    assert!((58.0..=62.0).contains(&secs), "{secs} s shown: {end}");
    assert_eq!(part(&end, " of drawing ").0, 0, "{end}");
}

#[test]
fn drawing_then_quiet_books_the_first_10_s_to_soon() {
    // Passes at 20 s, then 64 KB 3 s on and 64 KB more 30 s on, with nothing drawn.
    let end = a_quiet_game("gl-soon", 60_000, &|r, env, t0| {
        work(env, 0, 3, 0);
        tick_until(r, env, t0, 20_000, 23_000);
        grow(env, 64);
        tick_until(r, env, t0, 23_000, 50_000);
        grow(env, 64);
        tick_until(r, env, t0, 50_000, 60_000);
    });
    assert!(end.contains("with nothing drawn +128 KB ("), "{end}");
    let (kb, secs) = part(&end, " of drawing ");
    assert_eq!(kb, 64, "{end}");
    assert!((8.0..=12.0).contains(&secs), "{secs} s soon after drawing: {end}");
    assert_eq!(part(&end, "with the overlay shown ").0, 0, "{end}");
}

#[test]
fn the_overlay_look_is_timed_with_the_read() {
    // Each look takes 3 ms (a sleep never ends early): the game's line says its slowest read took that.
    let end = a_quiet_game("gl-timed", 30_000, &|r, env, t0| {
        env.overlay_takes = Duration::from_millis(3);
        tick_until(r, env, t0, 20_000, 30_000);
    });
    let slowest: f64 = end
        .rsplit("the slowest ")
        .next()
        .and_then(|ms| ms.strip_suffix(" ms"))
        .and_then(|ms| ms.parse().ok())
        .unwrap_or_else(|| panic!("no slowest in {end}"));
    assert!(slowest >= 3.0, "{slowest} ms: {end}");
}
