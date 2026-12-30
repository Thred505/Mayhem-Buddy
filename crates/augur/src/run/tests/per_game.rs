//! What a game's start, the same game's start again, and a game's end do to each field the game
//! loop keeps for one game. The fields are compared as their `Debug` text, against what a new loop holds.

use super::*;

/// The 50 fields kept for one game, in order, each as its `Debug` text.
fn per_game(r: &Runner) -> Vec<(&'static str, String)> {
    macro_rules! fields {
        ($($f:ident),* $(,)?) => {{
            // Every field of `Game`, by name: one added there and not here doesn't compile.
            let Game { $($f: _),* } = &r.game;
            vec![$((stringify!($f), format!("{:?}", r.game.$f))),*]
        }};
    }
    fields!(
        tracker,
        watch,
        last_slots,
        cards_gone,
        next_scan,
        triggers,
        low_start,
        you_missing,
        cant_tell_said,
        due,
        counts,
        capture_failed,
        failing_since,
        hook_refused,
        hook_restarted,
        hook_restarts,
        slow_said,
        pixel_missed,
        bands_saved,
        unread_said,
        slot_unread,
        slot_said,
        slot_lines,
        read_lines,
        reader,
        api,
        hidden_at,
        hides,
        hidden_for,
        longest_hide,
        clicks_waiting,
        looked_at,
        outside_said,
        outside_more,
        build,
        respawned,
        start,
        not_buys_said,
        game_names,
        why_now,
        why_closed,
        why_cards,
        last_ocr,
        stats_said,
        stats_none_said,
        start_said,
        start_now_said,
        first_clock,
        clock_said,
        dead_said,
    )
}

/// What a new loop holds in each of the 50, in the same order: written out here, not read from
/// `Runner::new`, so a wrong starting value in either place shows.
fn new_values() -> Vec<(&'static str, String)> {
    let (none, no, zero, empty) = ("None", "false", "0", "[]");
    let written = [
        ("last_slots", none),
        ("cards_gone", no),
        ("next_scan", none),
        ("low_start", no),
        ("you_missing", no),
        ("cant_tell_said", no),
        ("due", zero),
        ("counts", empty),
        ("capture_failed", no),
        ("failing_since", none),
        ("hook_refused", no),
        ("hook_restarted", no),
        ("hook_restarts", zero),
        ("slow_said", no),
        ("pixel_missed", no),
        ("bands_saved", zero),
        ("unread_said", none),
        ("slot_unread", "[None, None, None, None]"),
        ("slot_said", "[false, false, false, false]"),
        ("slot_lines", zero),
        ("read_lines", empty),
        ("hidden_at", none),
        ("hides", zero),
        ("hidden_for", "0ns"),
        ("longest_hide", "0ns"),
        ("clicks_waiting", empty),
        ("looked_at", none),
        ("outside_said", zero),
        ("outside_more", zero),
        ("build", none),
        ("respawned", none),
        ("not_buys_said", empty),
        ("game_names", "{}"),
        ("why_now", none),
        ("why_closed", none),
        ("why_cards", empty),
        ("last_ocr", none),
        ("stats_said", no),
        ("stats_none_said", no),
        ("start_said", no),
        ("start_now_said", no),
        ("first_clock", none),
        ("clock_said", no),
        ("dead_said", no),
    ];
    let made = [
        ("tracker", format!("{:?}", Tracker::default())),
        ("watch", format!("{:?}", Watch::default())),
        ("reader", format!("{:?}", ReaderLog::default())),
        ("api", format!("{:?}", ApiLog::new(QUICK))),
        ("start", format!("{:?}", StartWindow::default())),
        ("triggers", format!("{:?}", Triggers::default())),
    ];
    let order = [
        "tracker",
        "watch",
        "last_slots",
        "cards_gone",
        "next_scan",
        "triggers",
        "low_start",
        "you_missing",
        "cant_tell_said",
        "due",
        "counts",
        "capture_failed",
        "failing_since",
        "hook_refused",
        "hook_restarted",
        "hook_restarts",
        "slow_said",
        "pixel_missed",
        "bands_saved",
        "unread_said",
        "slot_unread",
        "slot_said",
        "slot_lines",
        "read_lines",
        "reader",
        "api",
        "hidden_at",
        "hides",
        "hidden_for",
        "longest_hide",
        "clicks_waiting",
        "looked_at",
        "outside_said",
        "outside_more",
        "build",
        "respawned",
        "start",
        "not_buys_said",
        "game_names",
        "why_now",
        "why_closed",
        "why_cards",
        "last_ocr",
        "stats_said",
        "stats_none_said",
        "start_said",
        "start_now_said",
        "first_clock",
        "clock_said",
        "dead_said",
    ];
    order
        .iter()
        .map(|&name| {
            let value = written.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string());
            let value = value.or_else(|| made.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone()));
            (name, value.unwrap_or_else(|| panic!("no new value for {name}")))
        })
        .collect()
}

/// The fields of `fields` whose text differs from `other`'s, by name.
fn differ(fields: &[(&'static str, String)], other: &[(&'static str, String)]) -> Vec<&'static str> {
    fields.iter().zip(other).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0).collect()
}

/// The text of field `name` in `fields`.
fn text<'a>(fields: &'a [(&'static str, String)], name: &str) -> &'a str {
    &fields.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no field {name}")).1
}

fn why(id: &str) -> Why {
    Why { id: id.into(), name: id.into(), why: id.into() }
}

fn in_session(phase: Phase, id: i64) -> Option<Session> {
    Some(Session { phase, queue: Some(2400), game_id: Some(id), unknown_phase: None })
}

/// Every per-game field (but `tracker`, `counts`, `watch`, `reader` and `api`, which game 77's passes
/// set already) and the three a restart keeps, set away from a new loop's values at `now`.
fn dirty(r: &mut Runner, now: Instant) {
    let before = |ago: u64| now.checked_sub(Duration::from_millis(ago)).unwrap();
    r.game.last_slots = Some((Layout::Three, vec![Some(1), None, None]));
    (r.game.cards_gone, r.game.next_scan, r.game.due) = (true, Some(now), 2);
    r.game.triggers.picked(now);
    (r.game.low_start, r.game.you_missing, r.game.cant_tell_said) = (true, true, true);
    (r.game.capture_failed, r.game.failing_since) = (true, Some(now));
    (
        r.game.hook_refused,
        r.game.hook_restarted,
        r.game.hook_restarts,
        r.game.slow_said,
        r.game.pixel_missed,
    ) = (true, true, 2, true, true);
    (r.game.bands_saved, r.game.unread_said) = (2, Some(now));
    (r.game.slot_unread, r.game.slot_said, r.game.slot_lines) =
        ([Some(now), None, None, None], [true, false, false, false], 1);
    r.game.read_lines = vec![line("Sneakerhead", 0.26)];
    (r.game.hidden_at, r.game.hides) = (Some(before(2_000)), 3);
    (r.game.hidden_for, r.game.longest_hide) = (Duration::from_secs(7), Duration::from_secs(5));
    (r.game.clicks_waiting, r.game.looked_at, r.game.outside_said, r.game.outside_more) =
        (vec![(1, 2)], Some(now), 2, 3);
    r.game.build = Some((Build { dead: true, ..Build::default() }, now));
    r.game.respawned = Some(now);
    let _ = r.game.start.answer(&[1055], &[], None, GameStart::NoEvents, now);
    (r.game.not_buys_said, r.game.game_names) =
        (vec![1055], BTreeMap::from([(1055, "Doran's Blade".to_string())]));
    (r.game.why_now, r.game.why_closed, r.game.last_ocr) = (Some(why("now")), Some(why("closed")), Some(now));
    r.game.why_cards = vec![1];
    (r.game.stats_said, r.game.stats_none_said, r.game.start_said, r.game.start_now_said) =
        (true, true, true, true);
    (r.game.first_clock, r.game.clock_said, r.game.dead_said) =
        (Some((now, Duration::from_secs(9))), true, true);
    r.whys_shown = BTreeSet::from(["dirty".to_string()]);
    (r.fields_saved, r.champion_said) = (true, true);
}

/// Game 77 at level 7 with its cards up, and every per-game field away from a new loop's (checked):
/// the loop, the env and the time of its last pass.
fn dirty_game<'a>(ocr: &'a Script, dir: &Path, t0: Instant) -> (Runner<'a>, FakeEnv, Instant) {
    let mut r = Runner::new(ocr, pack(), dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let now = ms(t0, to_level7(&mut r, &mut env, ocr, t0, CLIENT));
    dirty(&mut r, now);
    assert_eq!(differ(&per_game(&r), &new_values()).len(), 50, "every field is dirty: {:?}", per_game(&r));
    // The start sends no request: what it resets stays as it made it.
    r.lock = None;
    (r, env, now)
}

#[test]
fn a_new_loop_holds_what_each_game_starts_with() {
    let dir = logs_dir("per-game-loop");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let (got, want) = (per_game(&Runner::new(&ocr, pack(), &dir, Instant::now())), new_values());
    let names = |fields: &[(&'static str, String)]| fields.iter().map(|(n, _)| *n).collect::<Vec<_>>();
    assert_eq!(names(&got), names(&want), "the same fields, in the same order");
    assert_eq!(differ(&got, &want), Vec::<&str>::new(), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_game_starts_every_per_game_field_as_a_new_loop_has_it() {
    let dir = logs_dir("per-game-new");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let (mut r, mut env, now) = dirty_game(&ocr, &dir, t0);
    let fresh = new_values();
    // Game 77 ends with no end pass, so nothing its end resets is reset before the start; game 78 starts.
    assert_eq!(r.watcher.session(in_session(Phase::PostGame, 77)), vec![Change::Ended { id: Some(77) }]);
    assert_eq!(r.watcher.session(in_session(Phase::InGame, 78)), vec![Change::Started]);
    r.game_started(&mut env, now);
    assert_eq!(differ(&per_game(&r), &fresh), Vec::<&str>::new(), "{:?}", per_game(&r));
    assert!(
        r.whys_shown.is_empty() && !r.fields_saved && !r.champion_said,
        "a new game keeps none of the three"
    );
    assert_eq!((r.games(), r.counted), (2, Some(78)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_game_started_again_carries_its_picks_and_starts_the_rest_fresh() {
    let dir = logs_dir("per-game-again");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let (mut r, mut env, now) = dirty_game(&ocr, &dir, t0);
    let fresh = new_values();
    // The session and the Live Client both lost: game 77 ends as a lost session, and its end runs.
    for _ in 0..3 {
        assert_eq!(r.watcher.session(None), vec![]);
    }
    let pack = pack();
    let ended: Vec<Change> = (0..3).flat_map(|_| r.watcher.live(None, &pack)).collect();
    assert_eq!(ended, vec![Change::Ended { id: Some(77) }]);
    r.game_ended(&mut env, Some(77), now);
    let (id, tracker, counts) =
        r.carried.as_ref().map(|(id, t, c)| (*id, format!("{t:?}"), format!("{c:?}"))).unwrap();
    assert_eq!(id, 77);
    assert_ne!(tracker, text(&fresh, "tracker"), "the carried tracker holds the level 3 pick");
    // Its end reset some: everything (but the carried two) is dirty again before the start.
    dirty(&mut r, now);
    let dirty_now = differ(&per_game(&r), &fresh);
    assert_eq!(dirty_now.len(), 48, "all but tracker and counts: {dirty_now:?}");
    assert_eq!(r.watcher.session(in_session(Phase::InGame, 77)), vec![Change::Started]);
    r.game_started(&mut env, now);
    let after = per_game(&r);
    assert_eq!(text(&after, "tracker"), tracker, "the picks carry on");
    assert_eq!(text(&after, "counts"), counts, "and how they count");
    assert_eq!(differ(&after, &fresh), ["tracker", "counts"], "the rest starts fresh: {after:?}");
    assert_eq!(r.whys_shown, BTreeSet::from(["dirty".to_string()]), "the whys shown stay");
    assert!(r.fields_saved && r.champion_said, "the fields and the champion line are said already");
    assert_eq!((r.games(), r.counted), (1, Some(77)), "one game");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_end_resets_what_it_did_and_leaves_the_rest() {
    let dir = logs_dir("per-game-end");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let (mut r, mut env, now) = dirty_game(&ocr, &dir, t0);
    let fresh = new_values();
    assert_eq!(r.watcher.session(in_session(Phase::PostGame, 77)), vec![Change::Ended { id: Some(77) }]);
    let before = per_game(&r);
    r.game_ended(&mut env, Some(77), now);
    let after = per_game(&r);
    // The cards are up, not hidden, at the end: no pick is closed, so the whys stay. The reader's
    // minutes of game end, the hide that was on ends (2 s more hidden), and the outside clicks are said.
    assert_eq!(
        differ(&after, &before),
        [
            "tracker",
            "next_scan",
            "triggers",
            "counts",
            "failing_since",
            "reader",
            "hidden_at",
            "hidden_for",
            "outside_said",
            "outside_more",
            "start",
        ]
    );
    for name in ["tracker", "next_scan", "triggers", "counts", "failing_since", "hidden_at", "start"] {
        assert_eq!(text(&after, name), text(&fresh, name), "{name} is reset at the end");
    }
    assert_eq!((text(&after, "hidden_for"), text(&after, "outside_said")), ("9s", "0"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The median of `n` passes, the first at `from`, each `step` after the last.
fn median_pass(r: &mut Runner, env: &mut FakeEnv, from: Instant, step: Duration, n: u32) -> Duration {
    let mut took: Vec<Duration> = (0..n)
        .map(|k| {
            let now = from + step * k;
            env.now = Some(now);
            let started = std::time::Instant::now();
            std::hint::black_box(r.tick(env, now));
            started.elapsed()
        })
        .collect();
    took.sort();
    took[took.len() / 2]
}

#[test]
#[ignore = "a timing: run with --release --ignored --nocapture"]
fn a_game_pass_with_a_look_costs_what_it_did() {
    let (dir_down, dir_up) = (logs_dir("per-game-timing-down"), logs_dir("per-game-timing-up"));
    let dir_none = logs_dir("per-game-timing-nothing");
    // Level 3, dead with its pick owed, no cards: a look every 500 ms that finds none, at every timed pass.
    // The engine reads nothing, so the full read every 30 s finds no cards either.
    let down = {
        let ocr = Script(std::cell::RefCell::new(Vec::new()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir_down, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        tick_until(&mut r, &mut env, t0, 0, 4_000);
        let before = looks(&env);
        let median = median_pass(&mut r, &mut env, ms(t0, 4_500), Duration::from_millis(500), 1_000);
        assert_eq!(looks(&env) - before, 1_000, "every timed pass looks");
        median
    };
    // The cards up: a look every 200 ms, at every timed pass, most of them the band read a moment ago.
    let up = {
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir_up, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        tick_until(&mut r, &mut env, t0, 0, 4_000);
        assert!(r.game.tracker.cards_up());
        let before = looks(&env);
        let median = median_pass(&mut r, &mut env, ms(t0, 4_200), Duration::from_millis(200), 1_000);
        assert_eq!(looks(&env) - before, 1_000, "every timed pass looks");
        median
    };
    // Nothing holding: alive with nothing owed, past the 4 s after level 3's pick. No look; the passes 100 ms
    // apart, the 2 s polls among them.
    let none = {
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir_none, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
        let before = looks(&env);
        let median = median_pass(&mut r, &mut env, ms(t0, picked + 6_100), Duration::from_millis(100), 1_000);
        assert_eq!(looks(&env), before, "nothing holds: no look");
        median
    };
    println!(
        "a game pass with a look: cards down {:.1} µs, cards up {:.1} µs; with nothing holding {:.1} µs \
         (medians of 1,000); Runner {} bytes",
        down.as_secs_f64() * 1e6,
        up.as_secs_f64() * 1e6,
        none.as_secs_f64() * 1e6,
        std::mem::size_of::<Runner>()
    );
    let _ = std::fs::remove_dir_all(&dir_down);
    let _ = std::fs::remove_dir_all(&dir_up);
    let _ = std::fs::remove_dir_all(&dir_none);
}
