//! With no Mayhem game and no Mayhem champion select: the heaps trimmed and what's held said at 5
//! minutes, then at each hour of the same spell.

use super::game::MADE;
use super::*;

const MB: u64 = 1 << 20;
const MIN: u64 = 60_000;

fn idle_env() -> FakeEnv {
    FakeEnv {
        lock: Some(lock()),
        resources: Some(Resources { private: 92 * MB, private_most: 140 * MB, ..Resources::default() }),
        memory: Some(Memory {
            private: 80 * MB,
            ram: Some(61 * MB),
            read: Duration::from_millis(7),
            ..Memory::default()
        }),
        trim: Some(Duration::from_millis(1)),
        ..FakeEnv::default()
    }
}

fn idle_lines(dir: &Path) -> Vec<String> {
    let augur = read_log(dir, "augur.log");
    augur.lines().filter_map(|l| l.find("Idle for ").map(|at| l[at..].to_string())).collect()
}

#[test]
fn five_minutes_in_the_lobby_trim_the_heaps_and_say_what_is_held() {
    let dir = logs_dir("idle-lines");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 5 * MIN - 1_000);
    assert_eq!((idle_lines(&dir).len(), env.trims), (0, 0), "not before 5 min");
    tick_until(&mut r, &mut env, t0, 5 * MIN - 1_000, 15 * MIN);
    let lines = idle_lines(&dir);
    assert_eq!((lines.len(), env.trims), (1, 1), "once until the hour: {lines:?}");
    assert!(
        lines[0].starts_with(
            "Idle for 5 min: 92 MB of private memory; 92 MB after the heaps' caches were trimmed (1 ms); "
        ),
        "{lines:?}"
    );
    assert!(
        lines[0].ends_with(
            "; 80 MB private in all; Task Manager shows 61 MB; font atlas not made yet; overlay not seen; read in 7 ms"
        ),
        "{lines:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_long_idle_says_again_at_each_hour() {
    let dir = logs_dir("idle-hours");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 59 * MIN);
    assert_eq!(idle_lines(&dir).len(), 1);
    tick_until(&mut r, &mut env, t0, 59 * MIN, 125 * MIN);
    let lines = idle_lines(&dir);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[1].starts_with("Idle for 60 min: ") && lines[2].starts_with("Idle for 120 min: "),
        "{lines:?}"
    );
    assert_eq!(env.trims, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_spell_that_skipped_marks_says_one_line_then_waits_for_the_next() {
    let dir = logs_dir("idle-slept");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, t0);
    // The PC slept: the next pass is 130 minutes on, past three marks.
    r.tick(&mut env, ms(t0, 130 * MIN));
    r.tick(&mut env, ms(t0, 131 * MIN));
    let lines = idle_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    // In two parts: "N ms in all" between them is this machine's time.
    assert!(
        lines[0].starts_with(
            "Idle for 130 min: 92 MB of private memory; 92 MB after the heaps' caches were trimmed (1 ms); "
        ),
        "{lines:?}"
    );
    assert!(lines[0].ends_with(" ms in all; 80 MB private in all; Task Manager shows 61 MB; font atlas not made yet; overlay not seen; read in 7 ms"), "{lines:?}");
    r.tick(&mut env, ms(t0, 179 * MIN));
    assert_eq!(idle_lines(&dir).len(), 1);
    r.tick(&mut env, ms(t0, 180 * MIN));
    assert_eq!(idle_lines(&dir).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_or_a_champion_select_ends_the_spell_and_the_next_spell_counts_again() {
    let dir = logs_dir("idle-spells");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 200_000);
    // A Mayhem champion select at 3:20, for 4 min: no idle line in it, and the spell starts again after.
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 200_000, 440_000);
    assert_eq!(idle_lines(&dir).len(), 0, "a champion select isn't idle");
    // A game for 10 min: none in it either.
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 440_000, 1_040_000);
    assert_eq!(idle_lines(&dir).len(), 0, "a game isn't idle");
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 1_040_000, 1_042_000);
    env.session("Lobby", 2400, 0);
    // The spell counts from the game's end (at 1,040 s or a pass after): none at 4 min after it.
    tick_until(&mut r, &mut env, t0, 1_042_000, 1_280_000);
    assert_eq!(idle_lines(&dir).len(), 0, "not 5 min since the game's end yet");
    tick_until(&mut r, &mut env, t0, 1_280_000, 1_400_000);
    let lines = idle_lines(&dir);
    assert!(lines.len() == 1 && lines[0].starts_with("Idle for 5 min: "), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn league_closed_counts_as_idle() {
    let dir = logs_dir("idle-closed");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: None, ..idle_env() };
    tick_until(&mut r, &mut env, t0, 0, 5 * MIN + 10_000);
    assert_eq!(idle_lines(&dir).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_resources_each_mark_reads_once_and_says_nothing() {
    let dir = logs_dir("idle-none");
    let steps = Steps::default();
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { resources: None, steps: Some(steps.clone()), ..idle_env() };
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 15 * MIN);
    assert_eq!((idle_lines(&dir).len(), env.trims), (0, 0));
    let reads = steps.borrow().iter().filter(|&&s| s == "resources").count();
    assert_eq!(reads, 1, "one read at the 5-min mark, none on the passes after it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_idle_trim_that_fails_is_said() {
    let dir = logs_dir("idle-refused");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { trim: None, ..idle_env() };
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 5 * MIN + 10_000);
    let lines = idle_lines(&dir);
    assert!(
        lines[0].starts_with(
            "Idle for 5 min: 92 MB of private memory; trimming the heaps' caches failed: refused; "
        ),
        "{lines:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_then_five_idle_minutes_then_the_next_game_makes_a_new_engine() {
    let dir = logs_dir("idle-between-games");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    // A game to its end: its engine is made at the start and let go at the end's trim.
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), env.trims), (1, 1, 1));
    // Five idle minutes after it: the idle trim, with no engine held to let go.
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 6_000, 6_000 + 5 * MIN + 10_000);
    let lines = idle_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Idle for 5 min: "), "{lines:?}");
    assert!(!lines[0].contains("the OCR engine was let go"), "{lines:?}");
    // The idle mark asked for a release (a call) and found nothing to let go.
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get(), env.trims), (1, 2, false, 2));
    // The next game makes a new engine.
    let next = 6_000 + 5 * MIN + 10_000;
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, next, next + 4_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (2, 2, true));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A game up with its engine made, then its session lost until it ends: the engine is kept. The
/// time the end was settled by.
fn game_77_with_a_lost_session(r: &mut Runner, env: &mut FakeEnv, t0: Instant) -> u64 {
    env.session("InProgress", 2400, 77);
    tick_until(r, env, t0, 0, 4_000);
    env.lcu.remove(SESSION);
    tick_until(r, env, t0, 4_000, 11_000);
    11_000
}

#[test]
fn a_lost_session_s_kept_engine_goes_at_the_idle_mark() {
    let dir = logs_dir("idle-lost-session");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    let end = game_77_with_a_lost_session(&mut r, &mut env, t0);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (1, 0, true), "kept at the end");
    // Five idle minutes (the lobby): the mark lets the kept engine go and says so.
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, end, end + 5 * MIN + 10_000);
    let lines = idle_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("after the OCR engine was let go"), "{lines:?}");
    assert_eq!((ocr.releases.get(), ocr.made.get()), (1, false));
    // The next game makes its own, and nothing is let go twice.
    let next = end + 5 * MIN + 10_000;
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, next, next + 4_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get()), (2, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_session_s_kept_engine_goes_at_the_idle_mark_without_resources_too() {
    let dir = logs_dir("idle-lost-session-blind");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    let end = game_77_with_a_lost_session(&mut r, &mut env, t0);
    assert_eq!((ocr.releases.get(), ocr.made.get()), (0, true), "kept at the end");
    // The system can't say what is held: no idle line, but the engine goes all the same.
    env.resources = None;
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, end, end + 5 * MIN + 10_000);
    assert!(idle_lines(&dir).is_empty(), "{:?}", idle_lines(&dir));
    assert_eq!((ocr.releases.get(), ocr.made.get()), (1, false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_kept_engine_the_idle_mark_could_not_let_go_is_not_called_kept_by_the_next_game() {
    let dir = logs_dir("idle-lost-session-stays");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    ocr.holds_on.set(true);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    let end = game_77_with_a_lost_session(&mut r, &mut env, t0);
    assert_eq!((ocr.releases.get(), ocr.made.get()), (0, true), "kept at the end");
    // The mark's trim doesn't keep it: it asks to let it go, which can't be, and the kept state ends.
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, end, end + 5 * MIN + 10_000);
    assert_eq!((ocr.releases.get(), ocr.made.get()), (1, true), "asked, and it stayed");
    // Another game: no kept engine is left to be let go first.
    let next = end + 5 * MIN + 10_000;
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, next, next + 4_000);
    assert_eq!(ocr.releases.get(), 1, "nothing let go at the start");
    let augur = read_log(&dir, "augur.log");
    assert!(!augur.contains("let go first"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dodged_champion_select_ends_the_spell_and_the_next_one_counts_from_it() {
    let dir = logs_dir("idle-dodge");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 200_000);
    // A Mayhem champion select from 200 s to 260 s, then the lobby again with no game.
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 200_000, 260_000);
    env.session("Lobby", 2400, 0);
    // Not 5 min since the lobby began at 200 s (nor since the select's end): none at 300 s.
    tick_until(&mut r, &mut env, t0, 260_000, 300_000);
    assert_eq!(idle_lines(&dir).len(), 0);
    tick_until(&mut r, &mut env, t0, 300_000, 550_000);
    assert_eq!(idle_lines(&dir).len(), 0, "5 min count from the select's end");
    tick_until(&mut r, &mut env, t0, 550_000, 600_000);
    let lines = idle_lines(&dir);
    assert!(lines.len() == 1 && lines[0].starts_with("Idle for 5 min: "), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_champion_select_in_another_queue_counts_as_idle() {
    let dir = logs_dir("idle-other-queue");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = idle_env();
    // Draft pick (queue 400), not Mayhem: the spell goes on through it.
    env.session("ChampSelect", 400, 0);
    tick_until(&mut r, &mut env, t0, 0, 5 * MIN - 1_000);
    assert_eq!(idle_lines(&dir).len(), 0);
    tick_until(&mut r, &mut env, t0, 5 * MIN - 1_000, 5 * MIN + 10_000);
    let lines = idle_lines(&dir);
    assert!(lines.len() == 1 && lines[0].starts_with("Idle for 5 min: "), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_idle_spell_scans_once_at_its_first_mark() {
    let dir = logs_dir("idle-holders");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { holders: Some(crate::holders::Holders::default()), ..idle_env() };
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 125 * MIN);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory holders (5 min idle before any game): ").count(), 1, "{augur}");
    assert_eq!(
        (augur.matches("Memory holders (").count(), env.holders_asked),
        (1, 1),
        "the 60 and 120 min marks don't scan"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_idle_spell_scans_once() {
    let dir = logs_dir("idle-holders-twice");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { holders: Some(crate::holders::Holders::default()), ..idle_env() };
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 6 * MIN);
    // A game, then a second idle spell.
    let at = 6 * MIN;
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at + 4_000, at + 8_000);
    env.session("Lobby", 2400, 0);
    tick_until(&mut r, &mut env, t0, at + 8_000, at + 8_000 + 6 * MIN);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory holders (5 min idle before any game): ").count(), 1, "{augur}");
    assert_eq!(augur.matches("Memory holders (5 min idle after game 1): ").count(), 1, "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}
