use super::*;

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
fn a_why_goes_under_the_cards_as_its_style_s_name_and_why_or_as_the_second_line_or_not_at_all() {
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

#[test]
fn a_why_shows_once_a_game_under_the_cards_with_its_name_and_not_where_two_lines_are() {
    let dir = logs_dir("why-once");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    // Mystic Punch unlocks Punch loop, and nothing is under the cards: its name, then its why.
    assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    let log = read_log(&dir, "game-");
    let at = |line: &str| log.find(line).unwrap_or_else(|| panic!("{line:?} in\n{log}"));
    let (cards, why, under) = (
        at("Cards: S Mystic Punch, ✦ unlocks Punch loop | B Sneakerhead | few games Symphony of War"),
        at("Why: Punch loop"),
        at("Under the cards: Punch loop / Each spell's punch refunds the loop."),
    );
    assert!(cards < why && why < under, "in that order:\n{log}");
    // Picked: the screen is over, its why set aside in case the same cards come back.
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert!(r.why_now.is_none() && r.why_closed.is_some());
    // Level 7: Punch loop's play and its goal fill the two lines, so Blade Waltz's Waltz waits.
    *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
    env.build(7, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let level7 = 2000.max(at + 200);
    // The level comes with the next Live Client answer; then the reader looks.
    tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
    assert!(r.tracker.cards_up());
    let under = r.overlay().under;
    assert_eq!(under.len(), 2, "{under:?}");
    assert!(!under.iter().any(|l| l.contains("next cast")), "{under:?}");
    assert!(!r.whys_shown.contains("waltz"), "not shown, so not counted");
    let log = read_log(&dir, "game-");
    assert_eq!(log.matches("Why: ").count(), 1, "{log}");
    // The next game, after these cards are gone: its own whys.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    ocr.0.borrow_mut().clear();
    let mut at = level7 + 3_000;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.build(3, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 3_000);
    assert!(r.tracker.cards_up());
    assert_eq!(read_log(&dir, "game-").matches("Why: Punch loop").count(), 1, "the new game's log");
    assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_style_s_why_goes_under_the_first_style_s_line() {
    let dir = logs_dir("why-second");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // Punch loop without its goal: one line under the cards once it's started.
    r.swap_styles(why_styles(false, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
    env.build(7, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let level7 = 2000.max(at + 200);
    // The level comes with the next Live Client answer; then the reader looks.
    tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
    assert!(r.tracker.cards_up());
    // Punch loop's why has shown; Blade Waltz unlocks Waltz, whose why is the second line.
    assert_eq!(
        r.overlay().under,
        ["Punch loop: Weave autos between spells.", "Each step lands on the next cast."]
    );
    // A look without the cards: the tracker is back, and no why with it.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, level7 + 3_000, level7 + 3_200);
    let o = r.overlay();
    assert!(o.combo.is_some() && o.under.is_empty() && r.why_now.is_some(), "{o:?}");
    let log = read_log(&dir, "game-");
    for line in [
        "Why: Punch loop",
        "Why: Waltz",
        "Under the cards: Punch loop: Weave autos between spells. / Each step lands on the next cast.",
    ] {
        assert_eq!(log.matches(line).count(), 1, "{line:?} in\n{log}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_can_bring_a_why_and_cards_hidden_and_back_keep_it() {
    let dir = logs_dir("why-reroll");
    let ocr = Script(std::cell::RefCell::new(vec![
        line("Sneakerhead", 0.26),
        line("Symphony of War", 0.5),
        line("Blade Waltz", 0.74),
    ]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    // No card unlocks a style with a why.
    assert!(r.overlay().under.is_empty());
    assert!(r.why_now.is_none());
    // The middle card rerolls into Mystic Punch (the band memo trusts a read for 10 s).
    *ocr.0.borrow_mut() =
        vec![line("Sneakerhead", 0.26), line("Mystic Punch", 0.5), line("Blade Waltz", 0.74)];
    r.tick(&mut env, ms(t0, 11_000));
    let log = read_log(&dir, "game-");
    assert!(log.contains("Reroll, card 2: Symphony of War -> Mystic Punch"), "{log}");
    assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    // Said as its own line: the lines under the cards are said with the cards' first look.
    assert!(log.contains("Why: Punch loop") && !log.contains("Under the cards:"), "{log}");
    // A look without the cards takes the marks away, and the why with them.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    r.tick(&mut env, ms(t0, 11_200));
    assert!(r.why_now.is_some() && r.overlay().under.is_empty(), "{:?}", r.overlay());
    // The cards go for five looks with no click: hidden, not a pick. They come back: the same
    // screen, the same why, said once.
    let at = close_cards(&mut r, &mut env, t0, 11_200);
    assert!(r.tracker.hidden() && r.tracker.picks().is_empty());
    assert!(r.overlay().under.is_empty());
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
    assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    let log = read_log(&dir, "game-");
    assert!(
        log.contains("Cards hidden with no card clicked") && log.contains("The same cards are back\n"),
        "{log}"
    );
    assert_eq!(log.matches("Why: Punch loop").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_waits_through_a_hide_and_a_pick_made_as_the_cards_went_that_their_return_undoes() {
    let dir = logs_dir("why-went");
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
    let punch = ["Punch loop", "Each spell's punch refunds the loop."];
    assert_eq!(r.overlay().under, punch);
    // A popup under the cursor: one look without the cards, then a click on card 2 as they go.
    ocr.0.borrow_mut().clear();
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    r.tick(&mut env, ms(t0, 200));
    env.clicks = vec![(960, 450)];
    let gone = close_cards(&mut r, &mut env, t0, 200);
    assert!(r.tracker.hidden() && r.overlay().under.is_empty());
    assert!(r.why_now.is_none() && r.why_closed.is_some(), "set aside while hidden");
    // The watch ends: that click is the pick, the cards still hidden.
    tick_until(&mut r, &mut env, t0, gone, 21_500);
    assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
    // The same cards back undo it, and their why comes back with them, said once.
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 21_500, 25_000);
    assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
    assert_eq!(r.overlay().under, punch);
    let game = read_log(&dir, "game-");
    assert!(game.contains("that close wasn't a pick"), "{game}");
    assert_eq!(game.matches("Why: ").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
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
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    let log = read_log(&dir, "augur.log");
    assert_eq!((log.matches("Mayhem game started").count(), r.games()), (2, 1), "{log}");
    // Its cards again: Punch loop's why has shown this game.
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, at + 2_000, at + 4_000);
    assert!(r.tracker.cards_up());
    assert!(r.why_now.is_none(), "{:?}", r.why_now);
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
    assert!(r.tracker.cards_up());
    assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_screen_drops_the_last_screen_s_why_so_its_return_never_brings_it() {
    let dir = logs_dir("why-new-screen");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // Punch loop without its goal: one line under the cards once it's started.
    r.swap_styles(why_styles(false, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    // Mystic Punch picked, its why set aside with its screen.
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert!(r.why_now.is_none() && r.why_closed.is_some());
    // Level 7's screen, with no why of its own, hidden and back.
    let level7 = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
    *ocr.0.borrow_mut() = level7.clone();
    env.build(7, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let from = 2000.max(at + 200);
    tick_until(&mut r, &mut env, t0, from, from + 3_000);
    assert!(r.tracker.cards_up());
    let at = hide(&mut r, &mut env, &ocr, t0, from + 3_000);
    assert!(r.tracker.hidden());
    *ocr.0.borrow_mut() = level7;
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(read_log(&dir, "game-").contains("The same cards are back\n"));
    // Back with only its own line: Punch loop's why stayed with the first screen.
    assert_eq!(r.overlay().under, ["Punch loop: Weave autos between spells."]);
    assert!(r.why_now.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_style_s_card_read_late_brings_its_why_on_that_screen() {
    let dir = logs_dir("why-read-late");
    // Mystic Punch, whose style has a why, unread at first.
    let ocr = Script(std::cell::RefCell::new(vec![line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, false), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    assert!(r.why_now.is_none() && r.overlay().under.is_empty());
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    tick_until(&mut r, &mut env, t0, 0, 12_000);
    let game = read_log(&dir, "game-");
    assert_eq!(game.matches("Card 1 read: Mystic Punch").count(), 1, "{game}");
    assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
    assert_eq!(game.matches("Why: Punch loop").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_why_stays_with_its_screen_through_a_reroll_and_a_click_that_wasn_t_a_pick() {
    let dir = logs_dir("why-stays");
    let ocr = Script(std::cell::RefCell::new(vec![
        line("Mystic Punch", 0.26),
        line("Sneakerhead", 0.5),
        line("Blade Waltz", 0.74),
    ]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(why_styles(true, true), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    // Mystic Punch unlocks Punch loop, left of Blade Waltz's Waltz: Punch loop's why.
    let punch = ["Punch loop", "Each spell's punch refunds the loop."];
    assert_eq!(r.overlay().under, punch);
    // A reroll keeps it, though Waltz's why hasn't shown.
    *ocr.0.borrow_mut() =
        vec![line("Mystic Punch", 0.26), line("Symphony of War", 0.5), line("Blade Waltz", 0.74)];
    r.tick(&mut env, ms(t0, 11_000));
    assert!(read_log(&dir, "game-").contains("Reroll, card 2: Sneakerhead -> Symphony of War"));
    assert_eq!(r.overlay().under, punch);
    // A click on Mystic Punch, the cards close, and the same cards come back: that wasn't a
    // pick, and the screen has its why back, not Waltz's.
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 11_200));
    let at = close_cards(&mut r, &mut env, t0, 11_200);
    assert_eq!(r.tracker.picks(), &[Pick::Known(1)]);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
    assert_eq!(r.overlay().under, punch);
    let log = read_log(&dir, "game-");
    assert!(log.contains("that close wasn't a pick"), "{log}");
    assert_eq!(log.matches("Why: ").count(), 1, "{log}");
    assert_eq!(log.matches("Under the cards: Punch loop / Each spell").count(), 2, "{log}");
    // The game ends with that why up; the next one, with no cards yet, starts with none.
    let at = at + 2_000;
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    assert!(r.why_now.is_some());
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    ocr.0.borrow_mut().clear();
    let mut at = at + 2_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    assert!(r.why_now.is_none() && r.why_closed.is_none() && r.whys_shown.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
