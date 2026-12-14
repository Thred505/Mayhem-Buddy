//! TEMPORARY (shots): the screenshots the game loop takes, with copies of the screen made here.

use super::*;
use crate::run::shots::{Grab, Grabber};
use std::sync::{Arc, Mutex, mpsc};

type Asked = Arc<Mutex<Vec<Rect>>>;

/// A 1920x1080 monitor at 125 %, its copy 4x2.
fn tiny() -> Grab {
    Grab {
        bgra: [10, 20, 30, 0].repeat(8),
        w: 4,
        h: 2,
        monitor: Rect { x: 0, y: 0, w: 1920, h: 1080 },
        scale: 1.25,
        took: Duration::from_millis(3),
    }
}

/// Copies at once, and notes where each shot was asked for.
fn grabber(asked: &Asked) -> Grabber {
    let asked = Arc::clone(asked);
    Arc::new(move |near| {
        asked.lock().unwrap().push(near);
        Ok(tiny())
    })
}

/// Fails every copy, and notes each.
fn failing(asked: &Asked) -> Grabber {
    let asked = Arc::clone(asked);
    Arc::new(move |near| {
        asked.lock().unwrap().push(near);
        Err("the screen copy failed".into())
    })
}

/// Each copy waits for a word on the channel (then copies) or for it to close (then fails).
fn waiting(asked: &Asked) -> (Grabber, mpsc::Sender<()>) {
    let (go, wait) = mpsc::channel::<()>();
    let (asked, wait) = (Arc::clone(asked), Mutex::new(wait));
    let grabber: Grabber = Arc::new(move |near| {
        asked.lock().unwrap().push(near);
        match wait.lock().unwrap().recv() {
            Ok(()) => Ok(tiny()),
            Err(_) => Err("let go".into()),
        }
    });
    (grabber, go)
}

/// A Mayhem champion select on a 1024x576 client, with shots: the card pick (no champion yet),
/// and Kayle, Zed and Annie on the bench.
fn in_champ_select<'a>(ocr: &'a FakeOcr, dir: &Path, t0: Instant, grab: Grabber) -> (Runner<'a>, FakeEnv) {
    let mut r = Runner::new(ocr, bench_pack(), dir, t0).with_spells(spells_of).with_grabber(grab);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_576), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    env.benched(0, &[10, 238, 1]);
    (r, env)
}

/// A pass at `at` ms, then, once a shot it started has ended, a pass at the same time that says it.
fn pass(r: &mut Runner, env: &mut FakeEnv, t0: Instant, at: u64) {
    tick_at(r, env, ms(t0, at));
    r.shots.settle();
    tick_at(r, env, ms(t0, at));
}

/// How many copies `asked` holds once it has `n`, or after 5 s: a shot's thread may not have begun
/// yet when the pass that started it returns.
fn asked_for(asked: &Asked, n: usize) -> usize {
    let until = Instant::now() + Duration::from_secs(5);
    while asked.lock().unwrap().len() < n && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    asked.lock().unwrap().len()
}

/// augur.log's lines about a shot, without their time stamps.
fn shot_lines(dir: &Path) -> Vec<String> {
    read_log(dir, "augur.log")
        .lines()
        .filter_map(|l| l.split_once(" Shot "))
        .map(|(_, l)| l.to_string())
        .collect()
}

const IN_THE_SHOT: &str = "client window 1024x576 at 448,232, client area 1024x576 at 448,232; \
                           monitor 1920x1080 at 0,0, scale 125%; client area in the shot 1024x576 at 448,232; \
                           copy 3 ms, PNG ";

#[test]
fn the_card_pick_is_taken_once_two_seconds_in_with_the_client_read_for_it() {
    let dir = logs_dir("shots-card-pick");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    for at in [0, 1000, 1999] {
        pass(&mut r, &mut env, t0, at);
    }
    assert!(asked.lock().unwrap().is_empty(), "the cards may still be coming in");
    assert_eq!(r.client, None, "the loop itself reads no client during the card pick");
    pass(&mut r, &mut env, t0, 2000);
    assert_eq!(*asked.lock().unwrap(), [CLIENT_576.rect], "the shot read the client for itself");
    for at in [3000, 4000, 9000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert_eq!(asked.lock().unwrap().len(), 1, "once a run");
    let lines = shot_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("saved: shot-card-pick.png at "), "{lines:?}");
    assert!(lines[0].contains(&format!(", card pick; {IN_THE_SHOT}")), "{lines:?}");
    assert!(lines[0].ends_with(" MB"), "{lines:?}");
    assert!(read_log(&dir, "augur.log").contains(" Shots: on\n"), "said once, at the first pass");
    assert_eq!(image::open(dir.join("shot-card-pick.png")).unwrap().width(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_card_pick_over_within_two_seconds_has_no_shot_and_the_next_champion_select_tries_again() {
    let dir = logs_dir("shots-card-pick-quick");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    pass(&mut r, &mut env, t0, 0);
    pass(&mut r, &mut env, t0, 1000);
    // You take a card: the read at 2000 holds a champion.
    env.benched(99, &[10, 238, 1]);
    pass(&mut r, &mut env, t0, 2000);
    pass(&mut r, &mut env, t0, 3000);
    // A dodge: the gameflow read at 4000 is the lobby; at 6000 a new champion select's card pick.
    env.session("Lobby", 2400, 0);
    pass(&mut r, &mut env, t0, 4000);
    env.session("ChampSelect", 2400, 0);
    env.benched(0, &[]);
    pass(&mut r, &mut env, t0, 6000);
    pass(&mut r, &mut env, t0, 7000);
    assert!(asked.lock().unwrap().is_empty(), "no card pick shown for 2 s yet: {:?}", shot_lines(&dir));
    pass(&mut r, &mut env, t0, 8000);
    let lines = shot_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("saved: shot-card-pick.png at "), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_behind_another_window_or_minimized_waits_for_its_shot() {
    let dir = logs_dir("shots-client-behind");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    env.client = Some(ClientWindow { foreground: false, ..CLIENT_576 });
    for at in [0, 1000, 2000] {
        pass(&mut r, &mut env, t0, at);
    }
    env.client = Some(ClientWindow { minimized: true, ..CLIENT_576 });
    pass(&mut r, &mut env, t0, 3000);
    assert!(asked.lock().unwrap().is_empty(), "nothing of League to take");
    env.client = Some(CLIENT_576);
    pass(&mut r, &mut env, t0, 4000);
    assert_eq!(*asked.lock().unwrap(), [CLIENT_576.rect], "back in front: taken, no attempt lost");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_is_taken_once_it_settles_and_again_only_when_it_is_fuller() {
    let dir = logs_dir("shots-bench");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    env.benched(99, &[10, 238, 1]);
    pass(&mut r, &mut env, t0, 0);
    pass(&mut r, &mut env, t0, 1000);
    assert!(asked.lock().unwrap().is_empty(), "the bench may still be filling");
    pass(&mut r, &mut env, t0, 2000);
    assert_eq!(asked.lock().unwrap().len(), 1, "settled for 2 s");
    // One more joins at 3000: taken again once it settles.
    env.benched(99, &[10, 238, 1, 5]);
    for at in [3000, 4000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert_eq!(asked.lock().unwrap().len(), 1, "changed a second ago");
    pass(&mut r, &mut env, t0, 5000);
    assert_eq!(asked.lock().unwrap().len(), 2, "bench 4");
    // A swap (the same count) and one fewer: never taken again.
    env.benched(99, &[10, 238, 5, 1]);
    for at in [6000, 7000, 8000] {
        pass(&mut r, &mut env, t0, at);
    }
    env.benched(99, &[10, 0, 1]);
    for at in [9000, 10000, 11000, 12000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert_eq!(asked.lock().unwrap().len(), 2, "not fuller");
    // A full bench is taken at once.
    env.benched(99, &(1..=10).collect::<Vec<i64>>());
    pass(&mut r, &mut env, t0, 13000);
    assert_eq!(asked.lock().unwrap().len(), 3);
    let lines = shot_lines(&dir);
    let benches: Vec<&str> =
        lines.iter().map(|l| l.split(", ").nth(1).unwrap().split(';').next().unwrap()).collect();
    assert_eq!(benches, ["bench 3", "bench 4", "bench 10"], "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("card pick")), "held a champion from the first read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_shot_is_one_line_and_never_tried_again() {
    let dir = logs_dir("shots-failed");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, failing(&asked));
    for at in [0, 1000, 2000, 3000] {
        pass(&mut r, &mut env, t0, at);
    }
    // Holding, with a bench that settles, fails, then fills: no bench shot after the failure.
    env.benched(99, &[10, 238, 1]);
    for at in [4000, 5000, 6000, 7000] {
        pass(&mut r, &mut env, t0, at);
    }
    env.benched(99, &(1..=10).collect::<Vec<i64>>());
    for at in [8000, 9000, 10000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert_eq!(asked.lock().unwrap().len(), 2, "one card pick try, one bench try");
    let client = "client window 1024x576 at 448,232, client area 1024x576 at 448,232";
    assert_eq!(
        shot_lines(&dir),
        [
            format!("shot-card-pick.png not saved (card pick; {client}): the screen copy failed"),
            format!("shot-bench.png not saved (bench 3; {client}): the screen copy failed"),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shot_whose_thread_panics_is_one_line_and_never_tried_again() {
    let dir = logs_dir("shots-panic");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let noted = Arc::clone(&asked);
    let panics: Grabber = Arc::new(move |near| -> Result<Grab, String> {
        noted.lock().unwrap().push(near);
        panic!("a test's own panic on the shot thread")
    });
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, panics);
    for at in [0, 1000, 2000, 3000, 4000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert_eq!(asked.lock().unwrap().len(), 1);
    let lines = shot_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("shot-card-pick.png not saved (card pick; "), "{lines:?}");
    assert!(lines[0].ends_with("): its thread stopped"), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_cards_are_taken_once_a_run_with_league_in_front() {
    let dir = logs_dir("shots-cards");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_grabber(grabber(&asked));
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    env.window = Some(Window { rect: CLIENT, foreground: false });
    pass(&mut r, &mut env, t0, 0);
    assert!(asked.lock().unwrap().is_empty(), "League behind: no look, no shot");
    env.window = Some(Window { rect: CLIENT, foreground: true });
    pass(&mut r, &mut env, t0, 600);
    assert!(r.tracker.cards_up());
    assert_eq!(*asked.lock().unwrap(), [CLIENT]);
    // The cards close and come back: never taken again this run.
    let at = close_cards(&mut r, &mut env, t0, 600);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    for k in 1..=5 {
        pass(&mut r, &mut env, t0, at + 300 * k);
    }
    assert!(r.tracker.cards_up());
    assert_eq!(asked.lock().unwrap().len(), 1);
    let lines = shot_lines(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let want = ", first cards; game window 1920x1080 at 100,50; monitor 1920x1080 at 0,0, scale 125%; \
                game window in the shot 1920x1080 at 100,50; copy 3 ms";
    assert!(lines[0].starts_with("saved: shot-game-cards.png at ") && lines[0].contains(want), "{lines:?}");
    assert!(read_log(&dir, "game-").contains(&format!(" Shot {}", lines[0])), "the game log has it too");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shot_still_saving_never_holds_up_the_card_reader() {
    // The same game twice, with a shot whose copy never ends, and with no shots.
    let run = |grab: Option<Grabber>| {
        let dir = logs_dir(if grab.is_some() { "shots-reader-on" } else { "shots-reader-off" });
        let (ocr, t0) = (three_cards(), Instant::now());
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        if let Some(g) = grab {
            r = r.with_grabber(g);
        }
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        let times = tick_until(&mut r, &mut env, t0, 0, 3000);
        let _ = std::fs::remove_dir_all(&dir);
        (times, looks(&env), env.asked)
    };
    let asked = Asked::default();
    let (grab, go) = waiting(&asked);
    let on = run(Some(grab));
    assert_eq!(asked_for(&asked, 1), 1, "the shot started, and is still copying");
    assert_eq!(on, run(None), "the same passes, looks and requests");
    drop(go);
}

#[test]
fn a_due_shot_waits_for_the_one_saving_and_ten_seconds_of_saving_stop_the_shots() {
    let dir = logs_dir("shots-stuck");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (grab, go) = waiting(&asked);
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grab);
    for at in [0, 1000, 2000] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    assert_eq!(asked_for(&asked, 1), 1, "the card pick's copy started");
    // You hold a champion; the bench settles at 5000, but the card pick's shot is still saving.
    env.benched(99, &[10, 238, 1]);
    for at in [3000, 4000, 5000, 6000] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    assert_eq!(asked.lock().unwrap().len(), 1, "one at a time");
    // Let the card pick's copy end: its line, and the bench's copy starts at the same pass.
    go.send(()).unwrap();
    r.shots.settle();
    tick_at(&mut r, &mut env, ms(t0, 7000));
    assert_eq!(asked_for(&asked, 2), 2, "the bench's copy started");
    // It doesn't end: at 10 s, one line, and no more shots this run.
    for at in [8000, 12000, 16999] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    assert!(!read_log(&dir, "augur.log").contains("still saving"));
    tick_at(&mut r, &mut env, ms(t0, 17000));
    env.benched(99, &(1..=10).collect::<Vec<i64>>());
    for at in [18000, 19000] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    // The late copy ends after the stop: its line still comes, so no file changes without one.
    go.send(()).unwrap();
    r.shots.settle();
    tick_at(&mut r, &mut env, ms(t0, 20000));
    tick_at(&mut r, &mut env, ms(t0, 21000));
    assert_eq!(asked.lock().unwrap().len(), 2, "the full bench isn't taken: the shots stopped");
    let lines = shot_lines(&dir);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("saved: shot-card-pick.png at "), "{lines:?}");
    assert_eq!(lines[1], "shot-bench.png still saving after 10 s: no more shots this run");
    assert!(
        lines[2].starts_with("saved: shot-bench.png at ") && lines[2].contains(", bench 3; "),
        "{lines:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_with_shots_starts_by_clearing_the_last_run_s() {
    let dir = logs_dir("shots-start");
    std::fs::create_dir_all(&dir).unwrap();
    for n in ["shot-bench.png", "shot-game-cards.part", "game-000000000000001.log"] {
        std::fs::write(dir.join(n), b"x").unwrap();
    }
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_grabber(grabber(&asked));
    let mut env = FakeEnv::default();
    tick_at(&mut r, &mut env, t0);
    tick_at(&mut r, &mut env, ms(t0, 5000));
    assert!(!dir.join("shot-bench.png").exists() && !dir.join("shot-game-cards.part").exists());
    assert!(dir.join("game-000000000000001.log").exists(), "only the shots' own names go");
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches(" Shots: on; removed 2 from the last run\n").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_grabber_there_are_no_shots_and_no_files_touched() {
    let dir = logs_dir("shots-off");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("shot-bench.png"), b"an earlier run's").unwrap();
    let (ocr, t0) = (three_cards(), Instant::now());
    let mut r = Runner::new(&ocr, bench_pack(), &dir, t0).with_spells(spells_of);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_576), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    env.benched(0, &[10, 238, 1]);
    for at in (0..=6000).step_by(1000) {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    let log = read_log(&dir, "augur.log");
    assert!(!log.contains(" Shot") && shot_lines(&dir).is_empty(), "{log}");
    assert!(dir.join("shot-bench.png").exists(), "shots off: nothing of theirs is touched");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_cards_wait_for_league_in_front_and_out_of_fullscreen() {
    let dir = logs_dir("shots-cards-filters");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    // The cards are up before the shots are on, so each filter is met with the cards already up.
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    tick_at(&mut r, &mut env, t0);
    assert!(r.tracker.cards_up());
    let mut r = r.with_grabber(grabber(&asked));
    r.set_ink_in_captures(true);
    env.window = Some(Window { rect: CLIENT, foreground: false });
    pass(&mut r, &mut env, t0, 200);
    assert!(r.tracker.cards_up() && asked.lock().unwrap().is_empty(), "League behind");
    env.window = Some(Window { rect: CLIENT, foreground: true });
    r.fullscreen = true;
    pass(&mut r, &mut env, t0, 400);
    assert!(r.tracker.cards_up() && asked.lock().unwrap().is_empty(), "in Fullscreen");
    r.fullscreen = false;
    pass(&mut r, &mut env, t0, 600);
    assert_eq!(*asked.lock().unwrap(), [CLIENT]);
    let lines = shot_lines(&dir);
    let want = ", first cards; game window 1920x1080 at 100,50; the overlay's marks may show; monitor ";
    assert!(lines.len() == 1 && lines[0].contains(want), "{lines:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_champion_select_that_stops_answering_takes_no_bench_shot() {
    let dir = logs_dir("shots-404");
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    // You hold a champion at the first read; from 1000 champion select answers 404 (a dodge the
    // gameflow hasn't caught yet): its "bench" is no bench to take.
    env.benched(99, &[10, 238, 1]);
    pass(&mut r, &mut env, t0, 0);
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, String::new()));
    for at in [1000, 2000, 3000, 4000, 5000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert!(asked.lock().unwrap().is_empty(), "{:?}", shot_lines(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_whose_logs_are_off_takes_no_shots() {
    let dir = logs_dir("shots-logs-off");
    std::fs::write(&dir, b"a file where the logs folder goes").unwrap();
    let (ocr, t0, asked) = (three_cards(), Instant::now(), Asked::default());
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, grabber(&asked));
    assert!(!r.view().logs_on);
    env.benched(99, &[10, 238, 1]);
    for at in [0, 1000, 2000, 3000] {
        pass(&mut r, &mut env, t0, at);
    }
    assert!(asked.lock().unwrap().is_empty(), "no copy for a save that can't happen");
    let _ = std::fs::remove_file(&dir);
}
