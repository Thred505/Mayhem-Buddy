use super::*;
use augur_core::overlay::PickWhy;

/// `styles()` with why lines: Punch loop's (unique), with its goal or without, and with `waltz`
/// a second style, "Waltz", that Blade Waltz (4) unlocks, with a why of its own.
pub fn why_styles(goal: bool, waltz: bool) -> StylePack {
    let mut styles = styles();
    let punch = &mut styles.styles[0];
    (punch.fun, punch.why) = (true, "Each spell's punch refunds the loop.".into());
    if !goal {
        punch.goal = None;
    }
    if waltz {
        let mut w = styles.styles[0].clone();
        (w.id, w.name, w.play) = ("waltz".into(), "Waltz".into(), "Dance between casts.".into());
        (w.core, w.support, w.full, w.goal, w.fun) = (vec![4], vec![], 1, None, false);
        w.why = "Each step lands on the next cast.".into();
        styles.styles.push(w);
    }
    styles
}

#[test]
fn a_why_goes_above_the_cards_as_its_style_s_name_and_why_or_as_the_second_line_or_not_at_all() {
    let why = Why { id: "punch-loop".into(), name: "Punch loop".into(), why: "Punches refund.".into() };
    let with = |under: &[&str]| {
        let mut under: Vec<String> = under.iter().map(|l| l.to_string()).collect();
        with_why(&mut under, &why);
        under
    };
    assert_eq!(with(&[]), ["Punch loop", "Punches refund."]);
    assert_eq!(with(&["Waltz: Dance."]), ["Waltz: Dance.", "Punches refund."]);
    assert_eq!(with(&["Waltz: Dance.", "haste 85 / 135"]), ["Waltz: Dance.", "haste 85 / 135"]);
}

/// Punch loop's why, and Waltz's.
const PUNCH: &str = "Each spell's punch refunds the loop.";
const WALTZ: &str = "Each step lands on the next cast.";

/// The pick block's why as the overlay shows it now: `None` with no block, `Some(None)` for a
/// block without one. Nothing is above the cards beside the block.
fn in_block(r: &Runner) -> Option<Option<PickWhy>> {
    let o = r.overlay();
    assert!(o.under.is_empty(), "nothing above the cards: {o:?}");
    o.pick.map(|p| p.why)
}

/// A why in the pick block: `named` before it when it's another style's, or with no tracker.
fn why_of(named: Option<&str>, text: &str) -> Option<PickWhy> {
    Some(PickWhy { named: named.map(String::from), text: text.into() })
}

/// A why once a game on `client`: above the cards on `LINES_CLIENT`, in the pick block on `CLIENT`.
fn why_once_a_game(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-once-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(client, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    // Mystic Punch unlocks Punch loop, and nothing is above the cards: its name, then its why. In
    // the block, with no style started and so no tracker, the why alone, named.
    if block {
        assert_eq!(in_block(&r), Some(why_of(Some("Punch loop"), PUNCH)));
    } else {
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    }
    let log = this_game(&dir);
    let at = |line: &str| log.find(line).unwrap_or_else(|| panic!("{line:?} in\n{log}"));
    let said = if block {
        "Plan on the left: why Punch loop"
    } else {
        "Above the cards: Punch loop / Each spell's punch refunds the loop."
    };
    let (cards, why, under) = (
        at("Cards: S Mystic Punch, ✦ unlocks Punch loop | B Sneakerhead | few games Symphony of War"),
        at("Why: Punch loop"),
        at(said),
    );
    assert!(cards < why && why < under, "in that order:\n{log}");
    // Picked: the screen is over, its why set aside in case the same cards come back.
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert!(r.game.why_now.is_none() && r.game.why_closed.is_some());
    // Level 7: Punch loop's play and its goal fill the two lines, so Blade Waltz's Waltz waits.
    // The block has room for it, under Punch loop's plan, named.
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    let level7 = 2000.max(at + 200);
    // The level comes with the next Live Client answer; then the reader looks.
    tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
    assert!(r.game.tracker.cards_up());
    let log = this_game(&dir);
    if block {
        assert_eq!(in_block(&r), Some(why_of(Some("Waltz"), WALTZ)));
        assert!(r.whys_shown.contains("waltz"));
        assert_eq!(log.matches("Why: ").count(), 2, "{log}");
        let said = "Plan on the left: Punch loop: Weave autos between spells. / haste 85 / 135 · Q 2.2 s, \
                    W 7.6 s; why Waltz";
        assert_eq!(log.matches(said).count(), 1, "{log}");
    } else {
        let under = r.overlay().under;
        assert_eq!(under.len(), 2, "{under:?}");
        assert!(!under.iter().any(|l| l.contains("next cast")), "{under:?}");
        assert!(!r.whys_shown.contains("waltz"), "not shown, so not counted");
        assert_eq!(log.matches("Why: ").count(), 1, "{log}");
    }
    // The next game, after these cards are gone: its own whys.
    env.screen = Some(screen_of(&env, false));
    ocr.0.borrow_mut().clear();
    let mut at = level7 + 3_000;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    *ocr.0.borrow_mut() = read_on(client, three_cards().0.unwrap());
    env.build(3, false);
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, at, at + 3_000);
    assert!(r.game.tracker.cards_up());
    assert_eq!(this_game(&dir).matches("Why: Punch loop").count(), 1, "the new game's lines");
    assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_shows_once_a_game_above_the_cards_with_its_name_and_not_where_two_lines_are() {
    why_once_a_game(LINES_CLIENT);
}

#[test]
fn a_why_shows_once_a_game_in_the_pick_block_named_and_beside_a_two_line_plan_too() {
    why_once_a_game(CLIENT);
}

/// A second style's why on `client`, under the first style's line or its plan in the block.
fn second_style_s_why(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-second-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(client, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // Punch loop without its goal: one line above the cards once it's started.
    r.swap_styles(why_styles(false, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    let level7 = 2000.max(at + 200);
    // The level comes with the next Live Client answer; then the reader looks.
    tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
    assert!(r.game.tracker.cards_up());
    // Punch loop's why has shown; Blade Waltz unlocks Waltz, whose why is the second line. In the
    // block it goes under Punch loop's plan, named.
    if block {
        assert_eq!(in_block(&r), Some(why_of(Some("Waltz"), WALTZ)));
        let pick = r.overlay().pick.unwrap();
        let title = pick.combo.map(|c| c.title);
        assert_eq!(
            (title.as_deref(), pick.plan.as_deref()),
            (Some("Punch loop"), Some("Weave autos between spells."))
        );
    } else {
        assert_eq!(
            r.overlay().under,
            ["Punch loop: Weave autos between spells.", "Each step lands on the next cast."]
        );
    }
    // A look without the cards: the tracker is back, and no why with it.
    env.screen = Some(screen_of(&env, false));
    tick_until(&mut r, &mut env, t0, level7 + 3_000, level7 + 3_200);
    let o = r.overlay();
    assert!(o.combo.is_some() && o.under.is_empty() && o.pick.is_none() && r.game.why_now.is_some(), "{o:?}");
    let log = this_game(&dir);
    let said = if block {
        "Plan on the left: Punch loop: Weave autos between spells.; why Waltz"
    } else {
        "Above the cards: Punch loop: Weave autos between spells. / Each step lands on the next cast."
    };
    for line in ["Why: Punch loop", "Why: Waltz", said] {
        assert_eq!(log.matches(line).count(), 1, "{line:?} in\n{log}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_style_s_why_goes_under_the_first_style_s_line() {
    second_style_s_why(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_second_style_s_why_goes_under_the_first_style_s_plan_named() {
    second_style_s_why(CLIENT);
}

/// A why a reroll brings on `client`, kept through a hide.
fn a_reroll_s_why(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-reroll-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Sneakerhead", 0.26), line("Symphony of War", 0.5), line("Blade Waltz", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    // No card unlocks a style with a why.
    if block {
        assert_eq!(in_block(&r), Some(None));
    } else {
        assert!(r.overlay().under.is_empty());
    }
    assert!(r.game.why_now.is_none());
    // The middle card rerolls into Mystic Punch (the band memo trusts a read for 10 s).
    *ocr.0.borrow_mut() = read_on(
        client,
        vec![line("Sneakerhead", 0.26), line("Mystic Punch", 0.5), line("Blade Waltz", 0.74)],
    );
    r.tick(&mut env, ms(t0, 11_000));
    let log = this_game(&dir);
    assert!(log.contains("Reroll, card 2: Symphony of War -> Mystic Punch"), "{log}");
    let punch = ["Punch loop", "Each spell's punch refunds the loop."];
    let shows_punch = |r: &Runner| {
        if block {
            assert_eq!(in_block(r), Some(why_of(Some("Punch loop"), PUNCH)));
        } else {
            assert_eq!(r.overlay().under, punch);
        }
    };
    shows_punch(&r);
    // Said as its own line: the lines above the cards, or the block's, are said with the cards'
    // first look.
    assert!(log.contains("Why: Punch loop") && !log.contains("Above the cards:"), "{log}");
    assert!(!log.contains("Plan on the left:"), "{log}");
    // A look without the cards takes the marks away, and the why with them.
    env.screen = Some(screen_of(&env, false));
    r.tick(&mut env, ms(t0, 11_200));
    let o = r.overlay();
    assert!(r.game.why_now.is_some() && o.under.is_empty() && o.pick.is_none(), "{o:?}");
    // The cards go for five looks with no click: hidden, not a pick. They come back: the same
    // screen, the same why, said once.
    let at = close_cards(&mut r, &mut env, t0, 11_200);
    assert!(r.game.tracker.hidden() && r.game.tracker.picks().is_empty());
    let o = r.overlay();
    assert!(o.under.is_empty() && o.pick.is_none(), "{o:?}");
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.game.tracker.cards_up() && r.game.tracker.picks().is_empty());
    shows_punch(&r);
    let log = this_game(&dir);
    assert!(
        log.contains("Cards hidden with no card clicked") && log.contains("The same cards are back\n"),
        "{log}"
    );
    assert_eq!(log.matches("Why: Punch loop").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_can_bring_a_why_and_cards_hidden_and_back_keep_it() {
    a_reroll_s_why(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_reroll_can_bring_a_why_and_cards_hidden_and_back_keep_it() {
    a_reroll_s_why(CLIENT);
}

/// A why on `client` through a hide and a pick clicked as the cards went, which their return undoes.
fn a_why_through_a_hide(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-went-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(client, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    let punch = ["Punch loop", "Each spell's punch refunds the loop."];
    let shows_punch = |r: &Runner| {
        if block {
            assert_eq!(in_block(r), Some(why_of(Some("Punch loop"), PUNCH)));
        } else {
            assert_eq!(r.overlay().under, punch);
        }
    };
    shows_punch(&r);
    // A popup under the cursor: one look without the cards, then a click on card 2 as they go.
    ocr.0.borrow_mut().clear();
    env.screen = Some(screen_of(&env, false));
    r.tick(&mut env, ms(t0, 200));
    click_card(&mut env, client, 1);
    let gone = close_cards(&mut r, &mut env, t0, 200);
    let o = r.overlay();
    assert!(r.game.tracker.hidden() && o.under.is_empty() && o.pick.is_none(), "{o:?}");
    assert!(r.game.why_now.is_none() && r.game.why_closed.is_some(), "set aside while hidden");
    // The watch ends: that click is the pick, and the cards closed with it.
    tick_until(&mut r, &mut env, t0, gone, 21_500);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    // The same cards back undo it, and their why comes back with them, said once.
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 21_500, 25_000);
    assert!(r.game.tracker.cards_up() && r.game.tracker.picks().is_empty());
    shows_punch(&r);
    let game = this_game(&dir);
    assert!(game.contains("that close wasn't a pick"), "{game}");
    assert_eq!(game.matches("Why: ").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_waits_through_a_hide_and_a_pick_made_as_the_cards_went_that_their_return_undoes() {
    a_why_through_a_hide(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_why_waits_through_a_hide_and_a_pick_made_as_the_cards_went() {
    a_why_through_a_hide(CLIENT);
}

#[test]
fn a_why_shows_once_a_real_game_through_a_restart_of_the_same_game() {
    let dir = logs_dir("why-again");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    assert!(r.whys_shown.contains("punch-loop"));
    // The cards go; the client and the game are lost for three reads, then back with the same
    // game: one game still.
    let mut at = hide(&mut r, &mut env, &ocr, t0, 0);
    let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
    tick_until(&mut r, &mut env, t0, at, at + 7_000);
    (env.live, at) = (live, at + 7_000);
    // Its cards again, up as the game comes back: the restart's first look reads them (a restart doesn't
    // wait), and Punch loop's why has shown this game.
    unhide(&mut env, &ocr);
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    let log = read_log(&dir, "augur.log");
    assert_eq!((log.matches("Mayhem game started").count(), r.games()), (2, 1), "{log}");
    tick_until(&mut r, &mut env, t0, at + 2_000, at + 4_000);
    assert!(r.game.tracker.cards_up());
    assert!(r.game.why_now.is_none(), "{:?}", r.game.why_now);
    assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 1);
    // A new game: its own whys.
    let mut at = hide(&mut r, &mut env, &ocr, t0, at + 4_000);
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, at, at + 3_000);
    assert!(r.game.tracker.cards_up());
    assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// On `client`, a new screen with no why of its own, hidden and back: the last screen's why stays
/// with it.
fn a_new_screen_s_return(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-new-screen-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(client, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // Punch loop without its goal: one line above the cards once it's started.
    r.swap_styles(why_styles(false, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    // Mystic Punch picked, its why set aside with its screen.
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert!(r.game.why_now.is_none() && r.game.why_closed.is_some());
    // Level 7's screen, with no why of its own, hidden and back.
    let level7 = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    *ocr.0.borrow_mut() = level7.clone();
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    let from = 2000.max(at + 200);
    tick_until(&mut r, &mut env, t0, from, from + 3_000);
    assert!(r.game.tracker.cards_up());
    let at = hide(&mut r, &mut env, &ocr, t0, from + 3_000);
    assert!(r.game.tracker.hidden());
    *ocr.0.borrow_mut() = level7;
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(this_game(&dir).contains("The same cards are back\n"));
    // Back with only its own line, or its plan in the block: Punch loop's why stayed with the
    // first screen.
    if block {
        assert_eq!(in_block(&r), Some(None));
        assert_eq!(r.overlay().pick.and_then(|p| p.plan).as_deref(), Some("Weave autos between spells."));
    } else {
        assert_eq!(r.overlay().under, ["Punch loop: Weave autos between spells."]);
    }
    assert!(r.game.why_now.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_screen_drops_the_last_screen_s_why_so_its_return_never_brings_it() {
    a_new_screen_s_return(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_new_screen_drops_the_last_screen_s_why_so_its_return_never_brings_it() {
    a_new_screen_s_return(CLIENT);
}

/// On `client`, a style's card read late brings its why.
fn a_card_read_late(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-read-late-{}", client.w));
    // Mystic Punch, whose style has a why, unread at first.
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Sneakerhead", 0.5), line("Symphony of War", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    if block {
        assert_eq!(in_block(&r), Some(None));
        assert!(r.game.why_now.is_none());
    } else {
        assert!(r.game.why_now.is_none() && r.overlay().under.is_empty());
    }
    *ocr.0.borrow_mut() = read_on(client, three_cards().0.unwrap());
    tick_until(&mut r, &mut env, t0, 0, 12_000);
    let game = this_game(&dir);
    assert_eq!(game.matches("Card 1 read: Mystic Punch").count(), 1, "{game}");
    if block {
        assert_eq!(in_block(&r), Some(why_of(Some("Punch loop"), PUNCH)));
    } else {
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    }
    assert_eq!(game.matches("Why: Punch loop").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_style_s_card_read_late_brings_its_why_on_that_screen() {
    a_card_read_late(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_style_s_card_read_late_brings_its_why_on_that_screen() {
    a_card_read_late(CLIENT);
}

/// On `client`, a why stays with its screen through a reroll and a click that wasn't a pick.
fn a_why_stays_with_its_screen(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-stays-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Blade Waltz", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    // Mystic Punch unlocks Punch loop, left of Blade Waltz's Waltz: Punch loop's why.
    let punch = ["Punch loop", "Each spell's punch refunds the loop."];
    let shows_punch = |r: &Runner| {
        if block {
            assert_eq!(in_block(r), Some(why_of(Some("Punch loop"), PUNCH)));
        } else {
            assert_eq!(r.overlay().under, punch);
        }
    };
    shows_punch(&r);
    // A reroll keeps it, though Waltz's why hasn't shown.
    *ocr.0.borrow_mut() = read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Symphony of War", 0.5), line("Blade Waltz", 0.74)],
    );
    r.tick(&mut env, ms(t0, 11_000));
    assert!(this_game(&dir).contains("Reroll, card 2: Sneakerhead -> Symphony of War"));
    shows_punch(&r);
    // A click on Mystic Punch, the cards close, and the same cards come back: that wasn't a
    // pick, and the screen has its why back, not Waltz's.
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 11_200));
    let at = close_cards(&mut r, &mut env, t0, 11_200);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.game.tracker.cards_up() && r.game.tracker.picks().is_empty());
    shows_punch(&r);
    let log = this_game(&dir);
    assert!(log.contains("that close wasn't a pick"), "{log}");
    assert_eq!(log.matches("Why: ").count(), 1, "{log}");
    let said =
        if block { "Plan on the left: why Punch loop" } else { "Above the cards: Punch loop / Each spell" };
    assert_eq!(log.matches(said).count(), 2, "{log}");
    // The game ends with that why up; the next one, with no cards yet, starts with none.
    let at = at + 2_000;
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.game.why_now.is_some());
    env.screen = Some(screen_of(&env, false));
    ocr.0.borrow_mut().clear();
    let mut at = at + 2_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    assert!(r.game.why_now.is_none() && r.game.why_closed.is_none() && r.whys_shown.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_stays_with_its_screen_through_a_reroll_and_a_click_that_wasn_t_a_pick() {
    a_why_stays_with_its_screen(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_why_stays_with_its_screen_through_a_reroll_and_a_click_that_wasn_t_a_pick() {
    a_why_stays_with_its_screen(CLIENT);
}

#[test]
fn the_why_s_room_is_judged_on_the_game_window_with_league_in_front_or_behind() {
    // Level 7's cards: Punch loop's plan and goal fill the two lines above them, and Blade Waltz
    // unlocks Waltz. The cards are shown as League goes behind, when the overlay is empty: the
    // room is still the game window's, so beside the cards the why comes and on 4:3 it waits.
    for client in [CLIENT, LINES_CLIENT] {
        for foreground in [true, false] {
            let dir = logs_dir(&format!("why-behind-{}-{foreground}", client.w));
            let ocr = Script(std::cell::RefCell::new(read_on(client, three_cards().0.unwrap())));
            let t0 = Instant::now();
            let mut r = Runner::new(&ocr, pack(), &dir, t0);
            r.swap_styles(why_styles(true, true), "built in", &[]);
            let mut env = FakeEnv::default();
            in_mayhem_game(&mut env);
            env.build(3, false);
            at_client(&mut env, client, true);
            r.tick(&mut env, t0);
            click_card(&mut env, client, 0);
            r.tick(&mut env, ms(t0, 200));
            let at = close_cards(&mut r, &mut env, t0, 200);
            assert_eq!(r.game.tracker.known(), [1]);
            env.build(7, false);
            tick_until(&mut r, &mut env, t0, at, at + 2_500);
            assert_eq!(r.watcher.game().map(|g| g.level), Some(7));
            r.game_window = Some(Window { rect: client, foreground });
            let events = r.game.tracker.seen(&[Some(2), Some(4), None], click_areas(client, Layout::Three));
            assert!(matches!(events.first(), Some(Event::Shown(_))), "{events:?}");
            r.report(events);
            let case = format!("{client:?}, in front {foreground}");
            let why = r.game.why_now.as_ref().map(|w| w.name.as_str());
            assert_eq!(why, (client == CLIENT).then_some("Waltz"), "{case}");
            assert_eq!(r.pick_mode().is_some(), client == CLIENT, "{case}");
            if !foreground {
                assert_eq!(r.overlay(), Overlay::default(), "{case}: nothing drawn with League behind");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
fn a_flip_to_the_block_brings_the_why_the_lines_held_back_and_a_flip_back_drops_it() {
    let dir = logs_dir("why-flip");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    // Level 7's cards on 4:3: Punch loop's plan and goal fill the two lines, so Waltz's why waits.
    to_level7(&mut r, &mut env, &ocr, t0, LINES_CLIENT);
    let plan = ["Punch loop: Weave autos between spells.", "haste 85 / 135 · Q 2.2 s, W 7.6 s"];
    assert_eq!((r.overlay().under, r.game.why_now.is_none()), (plan.map(String::from).to_vec(), true));
    // League goes 16:9 between two looks: the block fits, and brings Waltz's why, named.
    let looked = looks(&env);
    *ocr.0.borrow_mut() = read_on(CLIENT, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    at_client(&mut env, CLIENT, true);
    let between = r.game.next_scan.expect("a look due") - Duration::from_millis(1);
    tick_at(&mut r, &mut env, between);
    assert_eq!(looks(&env), looked, "a pass without a look");
    assert_eq!(in_block(&r), Some(why_of(Some("Waltz"), WALTZ)));
    let log = this_game(&dir);
    assert_eq!(log.matches("Why: Waltz").count(), 1);
    // The log says where the plan went now, after the why, as with the cards' first look.
    let lines = format!("{} / {}", plan[0], plan[1]);
    let left = format!("Plan on the left: {lines}; why Waltz");
    let above = format!("Above the cards: {lines}");
    let (why, said) = (log.find("Why: Waltz").unwrap(), log.find(&left));
    assert!(said.is_some_and(|said| why < said), "{left:?} after the why in\n{log}");
    assert_eq!(log.matches(&above).count(), 1, "the cards' first look: {log}");
    // Back to 4:3 between two looks: the lines again, two of them, so the why shown in the block
    // has no room there.
    let looked = looks(&env);
    *ocr.0.borrow_mut() = read_on(LINES_CLIENT, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    at_client(&mut env, LINES_CLIENT, true);
    let between = r.game.next_scan.expect("a look due") - Duration::from_millis(1);
    tick_at(&mut r, &mut env, between);
    assert_eq!(looks(&env), looked, "a pass without a look");
    let o = r.overlay();
    assert_eq!((o.under, o.pick), (plan.map(String::from).to_vec(), None));
    assert!(r.game.why_now.is_some(), "still the screen's, with no room to show");
    let log = this_game(&dir);
    assert_eq!(log.matches("Why: ").count(), 2, "{log}");
    assert_eq!((log.matches(&left).count(), log.matches(&above).count()), (1, 2), "{log}");
    assert!(log.rfind(&above) > log.find(&left), "the lines again, said last: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_flip_while_the_marks_are_off_spends_no_why_until_the_cards_are_drawn_again() {
    let dir = logs_dir("why-flip-gone");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    // Level 7's cards on 4:3: two lines, so Waltz's why waits.
    to_level7(&mut r, &mut env, &ocr, t0, LINES_CLIENT);
    assert!(r.game.why_now.is_none());
    // A look without the cards: the marks go while the pick waits.
    env.screen = Some(screen_of(&env, false));
    let look = r.game.next_scan.expect("a look due");
    tick_at(&mut r, &mut env, look);
    assert!(r.game.cards_gone && r.game.tracker.cards_up() && r.overlay().cards.is_empty());
    // League goes 16:9 meanwhile, between two looks: nothing is drawn, so no why is spent.
    *ocr.0.borrow_mut() = read_on(CLIENT, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    at_client(&mut env, CLIENT, true);
    let looked = looks(&env);
    let between = r.game.next_scan.expect("a look due") - Duration::from_millis(1);
    tick_at(&mut r, &mut env, between);
    assert_eq!(looks(&env), looked, "a pass without a look");
    assert!(r.game.why_now.is_none() && !r.whys_shown.contains("waltz"));
    assert!(!this_game(&dir).contains("Why: Waltz"));
    // The cards drawn again, at 16:9: the block, and the why it has room for.
    let look = r.game.next_scan.expect("a look due");
    tick_at(&mut r, &mut env, look);
    assert!(!r.game.cards_gone && r.game.tracker.cards_up());
    assert_eq!(in_block(&r), Some(why_of(Some("Waltz"), WALTZ)));
    let log = this_game(&dir);
    assert_eq!(log.matches("Why: Waltz").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_flip_with_a_why_up_keeps_it_and_brings_no_other() {
    let dir = logs_dir("why-flip-up");
    // Mystic Punch unlocks Punch loop and Blade Waltz unlocks Waltz, each with a why.
    let three = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Blade Waltz", 0.74)];
    let ocr = Script(std::cell::RefCell::new(read_on(LINES_CLIENT, three.clone())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, LINES_CLIENT, true);
    r.tick(&mut env, t0);
    // On 4:3, Punch loop's name and its why above the cards; Waltz's could come next.
    assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    // League goes 16:9 between two looks: the why that's up moves into the block, and no other comes.
    *ocr.0.borrow_mut() = read_on(CLIENT, three);
    at_client(&mut env, CLIENT, true);
    let between = r.game.next_scan.expect("a look due") - Duration::from_millis(1);
    tick_at(&mut r, &mut env, between);
    assert_eq!(r.game.why_now.as_ref().map(|w| w.name.as_str()), Some("Punch loop"));
    assert_eq!(in_block(&r), Some(why_of(Some("Punch loop"), PUNCH)));
    let log = this_game(&dir);
    assert!(!r.whys_shown.contains("waltz") && !log.contains("Why: Waltz"), "{log}");
    assert_eq!(log.matches("Plan on the left: why Punch loop").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On `client`, a reroll that takes away the card a why came from takes the why too: the cards now up
/// can bring another, and the style's why can come back later in the game.
fn a_why_goes_with_its_card(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("why-goes-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Blade Waltz", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    let shows = |r: &Runner, name: &str, text: &str| {
        if block {
            assert_eq!(in_block(r), Some(why_of(Some(name), text)));
        } else {
            assert_eq!(r.overlay().under, [name, text]);
        }
    };
    shows(&r, "Punch loop", PUNCH);
    // Mystic Punch, Punch loop's card, rerolls into Symphony of War: its why goes and no longer counts
    // as shown, and Blade Waltz, still up, brings Waltz's.
    *ocr.0.borrow_mut() = read_on(
        client,
        vec![line("Symphony of War", 0.26), line("Sneakerhead", 0.5), line("Blade Waltz", 0.74)],
    );
    r.tick(&mut env, ms(t0, 11_000));
    let log = this_game(&dir);
    assert!(log.contains("Reroll, card 1: Mystic Punch -> Symphony of War"), "{log}");
    assert!(log.contains("Why gone: Punch loop (its card was rerolled away)\n"), "{log}");
    assert!(log.find("Why gone: Punch loop") < log.find("Why: Waltz"), "{log}");
    shows(&r, "Waltz", WALTZ);
    assert!(!r.whys_shown.contains("punch-loop") && r.whys_shown.contains("waltz"), "{:?}", r.whys_shown);
    // Symphony of War picked. Level 7's screen offers Mystic Punch again: Punch loop's why is back.
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 11_200));
    let at = close_cards(&mut r, &mut env, t0, 11_200);
    assert_eq!(r.game.tracker.known(), [3]);
    *ocr.0.borrow_mut() = read_on(client, vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, at + 200, at + 3_200);
    assert!(r.game.tracker.cards_up());
    shows(&r, "Punch loop", PUNCH);
    let log = this_game(&dir);
    assert_eq!(log.matches("Why: Punch loop\n").count(), 2, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_takes_away_the_why_of_the_card_it_takes_away() {
    a_why_goes_with_its_card(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_reroll_takes_away_the_why_of_the_card_it_takes_away() {
    a_why_goes_with_its_card(CLIENT);
}

/// The first screen's three cards on `CLIENT` with Punch loop's why up (Mystic Punch's), and the click
/// areas the tracker reads them in.
fn punch_s_why_up<'a>(dir: &Path, ocr: &'a Script, t0: Instant) -> (Runner<'a>, Vec<Rect>) {
    let mut r = Runner::new(ocr, pack(), dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, CLIENT, true);
    r.tick(&mut env, t0);
    assert_eq!(r.game.why_now.as_ref().map(|w| w.id.as_str()), Some("punch-loop"));
    assert_eq!(r.game.why_cards, [1], "Mystic Punch unlocks it");
    (r, click_areas(CLIENT, Layout::Three))
}

/// A click on the reroll button under card `slot` of `areas`.
fn click_reroll(r: &mut Runner, areas: &[Rect], slot: usize) {
    let zone = augur_core::geometry::reroll_zone(areas[slot]);
    let events = r.game.tracker.click(zone.x + zone.w / 2, zone.y + zone.h / 2);
    r.report(events);
}

#[test]
fn a_reroll_into_a_card_that_doesn_t_read_takes_the_why_and_the_card_read_late_brings_it_back() {
    let dir = logs_dir("why-goes-unread");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas) = punch_s_why_up(&dir, &ocr, Instant::now());
    // Card 1's reroll button, then a look with card 1 unread.
    click_reroll(&mut r, &areas, 0);
    let events = r.game.tracker.seen(&[None, Some(2), Some(3)], areas.clone());
    assert!(events.contains(&Event::RerollUnread { slot: 0, from: 1 }), "{events:?}");
    r.report(events);
    assert!(r.game.why_now.is_none() && !r.whys_shown.contains("punch-loop"), "{:?}", r.game.why_now);
    assert!(this_game(&dir).contains("Why gone: Punch loop (its card was rerolled away)\n"));
    // It reads late as Mystic Punch (a reroll can land on the same card): its why is back.
    let events = r.game.tracker.seen(&[Some(1), Some(2), Some(3)], areas);
    r.report(events);
    assert_eq!(r.game.why_now.as_ref().map(|w| w.id.as_str()), Some("punch-loop"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Punch's screen with a why up that came with `cards` and that no card leads to in the scene now,
/// as when a build turned fresh since it showed and a goal note took its card's place.
fn a_why_the_scene_lost<'a>(dir: &Path, ocr: &'a Script, cards: &[i64]) -> (Runner<'a>, Vec<Rect>, Why) {
    let (mut r, areas) = punch_s_why_up(dir, ocr, Instant::now());
    let lost = Why { id: "lost".into(), name: "Lost".into(), why: "Not these cards now.".into() };
    r.game.why_now = Some(lost.clone());
    r.game.why_cards = cards.to_vec();
    r.whys_shown.insert(lost.id.clone());
    (r, areas, lost)
}

#[test]
fn a_reroll_keeps_a_why_that_the_rerolled_card_didn_t_come_with() {
    let dir = logs_dir("why-kept");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas, lost) = a_why_the_scene_lost(&dir, &ocr, &[1]);
    click_reroll(&mut r, &areas, 1);
    let events = r.game.tracker.seen(&[Some(1), Some(4), Some(3)], areas);
    assert!(events.contains(&Event::Rerolled { slot: 1, from: 2, to: 4 }), "{events:?}");
    r.report(events);
    assert_eq!(r.game.why_now, Some(lost));
    assert!(!this_game(&dir).contains("Why gone:"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_of_the_card_a_why_came_with_takes_it_however_that_card_reads_now() {
    let dir = logs_dir("why-lost-goes");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas, _) = a_why_the_scene_lost(&dir, &ocr, &[1]);
    click_reroll(&mut r, &areas, 0);
    let events = r.game.tracker.seen(&[Some(4), Some(2), Some(3)], areas);
    assert!(events.contains(&Event::Rerolled { slot: 0, from: 1, to: 4 }), "{events:?}");
    r.report(events);
    assert!(r.game.why_now.is_none() && !r.whys_shown.contains("lost"), "{:?}", r.game.why_now);
    assert!(this_game(&dir).contains("Why gone: Lost (its card was rerolled away)\n"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_two_cards_came_with_stays_while_one_of_them_is_up() {
    let dir = logs_dir("why-two-cards");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas, lost) = a_why_the_scene_lost(&dir, &ocr, &[1, 2]);
    click_reroll(&mut r, &areas, 1);
    let events = r.game.tracker.seen(&[Some(1), Some(4), Some(3)], areas);
    assert!(events.contains(&Event::Rerolled { slot: 1, from: 2, to: 4 }), "{events:?}");
    r.report(events);
    assert_eq!(r.game.why_now, Some(lost));
    assert!(!this_game(&dir).contains("Why gone:"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_of_the_card_a_why_came_with_keeps_it_while_a_card_up_now_leads_to_it() {
    // Punch loop's why came with card 3 (as the scene read it then); Mystic Punch, still up, leads
    // to it now.
    let dir = logs_dir("why-led-now");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas) = punch_s_why_up(&dir, &ocr, Instant::now());
    r.game.why_cards = vec![3];
    click_reroll(&mut r, &areas, 2);
    let events = r.game.tracker.seen(&[Some(1), Some(2), Some(4)], areas);
    assert!(events.contains(&Event::Rerolled { slot: 2, from: 3, to: 4 }), "{events:?}");
    r.report(events);
    assert_eq!(r.game.why_now.as_ref().map(|w| w.id.as_str()), Some("punch-loop"));
    assert!(!this_game(&dir).contains("Why gone:"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_takes_no_why_it_didn_t_come_with_even_one_whose_cards_are_gone() {
    let dir = logs_dir("why-not-its-card");
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let (mut r, areas, lost) = a_why_the_scene_lost(&dir, &ocr, &[9]);
    click_reroll(&mut r, &areas, 1);
    let events = r.game.tracker.seen(&[Some(1), Some(4), Some(3)], areas);
    assert!(events.contains(&Event::Rerolled { slot: 1, from: 2, to: 4 }), "{events:?}");
    r.report(events);
    assert_eq!(r.game.why_now, Some(lost));
    assert!(!this_game(&dir).contains("Why gone:"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_log_s_ult_encore_goes_when_ultimate_revolution_is_rerolled_away() {
    // Katarina's 22:38 screen in the v0.7.7 log: Ultimate Unstoppable and Ethereal Weapon picked,
    // Ultimate Revolution's ✦ Ult encore why above the cards, then card 3 rerolled into Overloaded.
    // The styles and the cards are copies of that day's records, so a data refresh can't change the
    // case.
    let json = r#"{"schema": 1, "version": 20, "patch": "16.24",
          "styles": [
            {"id": "ult-encore", "name": "Ult encore", "kind": "generic", "roles": ["tank", "mage"],
             "skip": [1, 32], "core": [1088], "support": [3055, 1011, 1413], "full": 3,
             "play": "Cast your ult and it comes back at once: cast it again, or save it for the next fight.",
             "fun": true,
             "why": "Ultimate Revolution refreshes your ult once, and Can't Touch This makes you invulnerable on each cast."},
            {"id": "auto-katarina-ethereal-weapon-third-times-the-harm", "name": "Ethereal Weapon chain",
             "kind": "champion", "champions": [55], "core": [1029, 3016], "full": 2, "play": "", "source": "auto"},
            {"id": "auto-katarina-ultimate-unstoppable-spin-to-win", "name": "Spin To Win chain",
             "kind": "champion", "champions": [55], "core": [1112, 1214], "full": 2, "play": "", "source": "auto"}],
          "champions": {"55": {"roles": ["assassin", "mage"], "damage": "ad"},
                        "1": {"roles": ["mage"], "damage": "ap"}, "32": {"roles": ["tank"], "damage": "ap"}}}"#;
    let (styles, warnings) = StylePack::from_json(json).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let aug = |id, name: &str, rarity, tags: &[&str]| Augment {
        id,
        name: name.into(),
        rarity,
        tags: tags.iter().map(|t| t.to_string()).collect(),
    };
    let (silver, gold, prismatic) = (Rarity::Silver, Rarity::Gold, Rarity::Prismatic);
    let mut pack = pack();
    // Sorted by id, as a loaded pack is: names are found by binary search.
    pack.augments = vec![
        aug(1011, "Can't Touch This", prismatic, &[]),
        aug(1029, "Ethereal Weapon", gold, &[]),
        aug(1088, "Ultimate Revolution", prismatic, &[]),
        aug(1112, "Ultimate Unstoppable", silver, &[]),
        aug(1115, "Scopiest Weapons", prismatic, &[]),
        aug(1214, "Spin To Win", silver, &["haste"]),
        aug(1310, "Clown College", prismatic, &[]),
        aug(1332, "Ominous Pact", prismatic, &["ap", "tank", "heal", "mobility"]),
        aug(2087, "Archmage", prismatic, &[]),
        aug(2123, "Overloaded", prismatic, &[]),
        aug(3016, "Third Times the Harm", prismatic, &[]),
    ];
    pack.champions = vec![Champion { id: 55, name: "Katarina".into(), alias: "Katarina".into() }];
    pack.tiers.clear();
    let reasons = Reasons::default();
    let picks = [1112, 1029];
    let s = Scene {
        pack: &pack,
        styles: &styles,
        champion: Some(55),
        picks: &picks,
        build: None,
        reasons: &reasons,
    };
    let before = [1011, 1332, 1088, 1115];
    let after = [1011, 2087, 2123, 1310];
    assert_eq!(s.active().map(|a| a.name.as_str()), Some("Ethereal Weapon chain"));
    assert_eq!(s.why(&before, &BTreeSet::new()).map(|w| w.id), Some("ult-encore".into()));
    assert!(s.why_up(&before, "ult-encore"));
    assert!(!s.why_up(&after, "ult-encore"), "Can't Touch This, still up, is only its support");
    assert_eq!(s.why_cards(&before, "ult-encore"), [1088], "it comes with Ultimate Revolution alone");
}
