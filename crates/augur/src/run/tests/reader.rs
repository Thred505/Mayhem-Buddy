use super::*;
use crate::watch::tests::retitled;

#[test]
fn only_notes_that_start_with_a_word_of_ours_lose_their_capital() {
    let note = |n: Note| after_comma(&n);
    assert_eq!(note(Note::Reason { line: "AP augment, you're AD".into() }), "AP augment, you're AD");
    assert_eq!(note(Note::Feed { line: "Bees!!! feeds it: on-hit".into() }), "Bees!!! feeds it: on-hit");
    assert_eq!(
        note(Note::Unlocks { style: "Punch loop".into(), star: false, target: None }),
        "unlocks Punch loop"
    );
    let target = Some(("haste".to_string(), 220.0));
    assert_eq!(
        note(Note::Unlocks { style: "Archmage loop".into(), star: false, target }),
        "unlocks Archmage loop · haste 220"
    );
    assert_eq!(
        note(Note::Builds { style: "Punch loop".into(), n: 2, full: 2, star: false }),
        "builds Punch loop (2 of 2)"
    );
    // A unique style's note keeps its star; the word after it loses its capital.
    assert_eq!(
        note(Note::Unlocks { style: "Kamikaze".into(), star: true, target: None }),
        "✦ unlocks Kamikaze"
    );
    assert_eq!(
        note(Note::Builds { style: "Bloodlust medic".into(), n: 2, full: 3, star: true }),
        "✦ builds Bloodlust medic (2 of 3)"
    );
}

/// A Mayhem game with the three cards up and read at `t0`.
fn cards_up_at_t0<'a>(ocr: &'a Script, dir: &Path, t0: Instant) -> (Runner<'a>, FakeEnv) {
    let mut r = Runner::new(ocr, pack(), dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    assert!(r.game.tracker.cards_up());
    (r, env)
}

#[test]
fn hidden_cards_say_so_and_keep_the_hook() {
    let dir = logs_dir("run-hidden");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let at = hide(&mut r, &mut env, &ocr, t0, 0);
    assert!(r.game.tracker.hidden() && env.listening, "hidden keeps the hook");
    assert_eq!(r.game.tracker.picks(), &[]);
    let game = this_game(&dir);
    assert!(game.contains("Cards hidden with no card clicked (0 clicks elsewhere): not a pick"), "{game}");
    assert!(!game.contains("unknown pick"), "{game}");
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, at, at + 300);
    let game = this_game(&dir);
    assert!(game.contains("The same cards are back") && !game.contains("that close wasn't a pick"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_keep_the_cards_pace_for_twenty_seconds_and_the_hook_all_along() {
    let dir = logs_dir("run-hidden-watch");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let hidden = hide(&mut r, &mut env, &ocr, t0, 0);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, hidden, hidden + 10_000);
    let n = looks(&env) - before;
    assert!((48..=51).contains(&n), "the cards pace: {n} looks in 10 s");
    tick_until(&mut r, &mut env, t0, hidden + 10_000, hidden + 20_400);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, hidden + 20_400, hidden + 30_400);
    let n = looks(&env) - before;
    assert!((19..=21).contains(&n), "a pick owed: {n} looks in 10 s");
    assert!(env.listening, "the hook stays on through the hide");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_long_into_a_hide_counts_at_the_next_look() {
    // Picked late, when dead: the cards back after a long hide, clicked at once.
    // A pick is owed, so the looks come every 0.5 s and a click can't bring one sooner.
    let dir = logs_dir("run-hidden-click");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let hidden = hide(&mut r, &mut env, &ocr, t0, 0);
    // The last look at +30.0 s, the next due at +30.5 s; a click at +30.25 s.
    tick_until(&mut r, &mut env, t0, hidden, hidden + 30_250);
    unhide(&mut env, &ocr);
    env.clicks = vec![(960, 450)];
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, hidden + 30_250, hidden + 30_450);
    assert_eq!(looks(&env), before, "no look before the pace's");
    tick_until(&mut r, &mut env, t0, hidden + 30_450, hidden + 30_550);
    assert_eq!(looks(&env) - before, 1);
    assert!(this_game(&dir).contains("Clicked card 2"));
    ocr.0.borrow_mut().clear();
    close_cards(&mut r, &mut env, t0, hidden + 30_550);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pick_settled_at_the_watch_s_end_closes_its_cards_and_their_return_undoes_it_at_the_next_look() {
    for late in [false, true] {
        let dir = logs_dir(if late { "run-went-late" } else { "run-went" });
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        env.build(3, false); // alive, as the answers say: no "can't tell" looks
        // A popup under the cursor: one look without the cards, then a click on card 2.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 200));
        env.clicks = vec![(960, 450)];
        let gone = close_cards(&mut r, &mut env, t0, 200);
        let game = this_game(&dir);
        assert!(
            game.contains(
                "Cards hidden right after a click on card 2: that's the pick unless they come back"
            ),
            "{game}"
        );
        assert_eq!(r.game.tracker.picks(), &[]);
        let hidden = r.game.hidden_at.expect("hidden").saturating_duration_since(t0).as_millis() as u64;
        // The watch ends with no Back: that click is the pick, and the cards close with it, as a pick's do.
        // The hook goes off, and the hide's time ends there.
        tick_until(&mut r, &mut env, t0, gone, hidden + 20_500);
        assert!(this_game(&dir).contains("Picked Sneakerhead (clicked as the cards went out of view)"));
        assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
        assert!(
            !r.game.tracker.hidden() && !r.game.tracker.cards_up() && !env.listening,
            "closed, the hook off"
        );
        let took = r.game.hidden_for.as_millis();
        assert!((20_000..20_400).contains(&took), "the hide ends at the settle: {took} ms");
        let from = if late {
            // Past the pick's 4 s nothing is owed, so nothing looks: the cards back aren't seen, and the settled
            // pick stands for now. A click on them counts for nothing. (FakeEnv keeps it while the hook is off, and
            // it reaches the tracker at the next look, which drops it: no screen is up then. The soak's `Counted`
            // models a hook that doesn't hear it.)
            tick_until(&mut r, &mut env, t0, hidden + 20_500, hidden + 28_000);
            assert_eq!(r.dead(ms(t0, hidden + 28_000)), Some(false), "alive, as the answers say");
            unhide(&mut env, &ocr);
            env.clicks = vec![(592, 450)];
            let before = looks(&env);
            tick_until(&mut r, &mut env, t0, hidden + 28_000, hidden + 31_000);
            assert_eq!(looks(&env), before, "no look, and the click unheard");
            assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
            // A death: its first look, 1 s after it's learned, reads them.
            env.build(3, true);
            let died = r.next_live.saturating_duration_since(t0).as_millis() as u64;
            tick_until(&mut r, &mut env, t0, hidden + 31_000, died + 1_100);
            died + 1_100
        } else {
            // Back within the pick's 4 s of looks: the next of them reads them.
            unhide(&mut env, &ocr);
            tick_until(&mut r, &mut env, t0, hidden + 20_500, hidden + 21_100);
            hidden + 21_100
        };
        let game = this_game(&dir);
        assert!(game.contains("The same cards are back: that close wasn't a pick"), "late {late}: {game}");
        if late {
            assert!(!game.contains("Clicked card 1"), "the click before that look wasn't counted: {game}");
        }
        assert!(
            r.game.tracker.cards_up() && env.listening && r.game.tracker.picks().is_empty(),
            "late {late}"
        );
        // Clicked now, in view: that's the pick.
        env.clicks = vec![(592, 450)];
        let at = tick_until_look(&mut r, &mut env, t0, from, from + 1_000);
        ocr.0.borrow_mut().clear();
        close_cards(&mut r, &mut env, t0, at);
        assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)], "late {late}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_hook_turned_off_at_a_settle_is_never_started_again_though_the_mouse_moves() {
    let dir = logs_dir("run-went-deaf");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    env.build(3, false); // alive, as the answers say: no "can't tell" looks
    // A popup under the cursor: one look without the cards, then a click on card 2, and the watch's settle.
    ocr.0.borrow_mut().clear();
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    r.tick(&mut env, ms(t0, 200));
    env.clicks = vec![(960, 450)];
    let gone = close_cards(&mut r, &mut env, t0, 200);
    let hidden = r.game.hidden_at.expect("hidden").saturating_duration_since(t0).as_millis() as u64;
    tick_until(&mut r, &mut env, t0, gone, hidden + 20_500);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)], "settled");
    assert!(!env.listening, "the hook off at the settle");
    // Three minutes of a moving mouse that no hook hears. The hook is off, so nothing restarts it: not at the
    // pick's looks, and not in the passes without a look.
    let starts = env.hook_starts;
    (env.mouse_moving, env.hook_deaf) = (true, true);
    tick_until(&mut r, &mut env, t0, hidden + 20_500, hidden + 200_000);
    assert_eq!(env.hook_starts, starts, "never started again");
    assert!(!env.listening && r.game.hook_restarts == 0);
    assert!(!this_game(&dir).contains(RESTARTED), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pentakill_screen_clicked_as_it_went_stays_the_event_s_at_the_settle_and_at_the_next_screen() {
    // The runner's pick count asks `closed()` which screen a pick came from as it lands.
    // Clicked as the cards went, the pick lands at the settle or at the next screen: each time
    // from the hidden screen, so the event's pick stays the event's and level 3's stays owed.
    let dir = logs_dir("run-went-event");
    let t0 = Instant::now();
    let mut event = pack();
    for (a, id) in event.augments.iter_mut().zip([EVENT_CARDS[1], EVENT_CARDS[2], EVENT_CARDS[0]]) {
        a.id = id;
    }
    for next_screen in [false, true] {
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let mut r = Runner::new(&ocr, event.clone(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // A look without the cards, a click on card 2 (THRASH's id) as they go, then the hide.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 200));
        env.clicks = vec![(960, 450)];
        let gone = close_cards(&mut r, &mut env, t0, 200);
        assert_eq!(r.game.tracker.picks(), &[], "next screen {next_screen}");
        if next_screen {
            // Within the watch: two cards changed, another screen.
            *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
            tick_until(&mut r, &mut env, t0, gone, gone + 500);
            assert!(r.game.tracker.cards_up());
        } else {
            tick_until(&mut r, &mut env, t0, gone, 21_500);
            assert!(!r.game.tracker.hidden() && !env.listening, "settled: its cards closed, the hook off");
            // The event's pick leaves level 3's owed: the hidden cards' looks go on each half second, as before
            // the settle.
            assert_eq!(r.owed(3), 1);
            assert_eq!(
                r.scan_for(3, ms(t0, 30_000)),
                Some(ScanFor::By(augur_core::triggers::Trigger::Hidden)),
                "past the pick's 4 s, the hidden cards' looks hold"
            );
            let before = looks(&env);
            tick_until(&mut r, &mut env, t0, 26_000, 36_000);
            let n = looks(&env) - before;
            assert!((19..=21).contains(&n), "a look each half second after the settle: {n} in 10 s");
        }
        assert_eq!(r.game.tracker.picks(), &[Pick::Known(EVENT_CARDS[2])], "next screen {next_screen}");
        let events: Vec<bool> = r.game.counts.iter().map(|c| matches!(c, Counts::Event)).collect();
        assert_eq!((events, r.regular_picks()), (vec![true], 0), "next screen {next_screen}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_capture_while_hidden_drops_the_click_held_for_the_next_look() {
    let dir = logs_dir("run-hidden-no-look");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let at = hide(&mut r, &mut env, &ocr, t0, 0);
    env.clicks = vec![(960, 450)];
    env.screen = None; // the capture fails
    tick_until(&mut r, &mut env, t0, at, at + 250);
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, at + 250, at + 700);
    let game = this_game(&dir);
    assert!(game.contains("The same cards are back") && !game.contains("Clicked card 2"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_that_never_come_back_are_an_unknown_pick_at_the_game_s_end() {
    let dir = logs_dir("run-hidden-gone");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let at = hide(&mut r, &mut env, &ocr, t0, 0);
    assert_eq!(r.game.tracker.picks(), &[], "no pick until the game's end");
    env.hook_events = 1234;
    env.hook_late = 16;
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    let game = this_game(&dir);
    let unknown =
        game.find("Cards closed without a click on a card (0 clicks elsewhere): unknown pick").expect(&game);
    assert!(unknown < game.find("Game over").expect(&game), "{game}");
    assert!(game.contains("Picks recorded: unknown"), "{game}");
    assert!(game.contains("Cards hidden: 1 time, "), "{game}");
    assert!(
        game.contains("Mouse hook: 1234 mouse events, the slowest reached Augur 16 ms after it happened"),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_lines_are_all_in_augur_log_and_no_game_log_is_written() {
    // A game with a hide and the hook's counts, then one with card reading off.
    let dir = logs_dir("run-game-log-in-augur");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let at = hide(&mut r, &mut env, &ocr, t0, 0);
    (env.hook_events, env.hook_late) = (1234, 16);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    let first = this_game(&dir);
    let over = first.find("Game over.").expect(&first);
    for line in ["Cards hidden: 1 time, ", "Mouse hook: 1234 mouse events, the slowest reached Augur 16 ms"] {
        assert!(first.find(line).expect(line) > over, "{line:?} after the game's end: {first}");
    }
    r.reading_off();
    let mut at = at + 2_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78), ("EndOfGame", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    let second = this_game(&dir);
    assert!(second.contains(" Card reader: off (no English OCR)\n"), "{second}");
    assert!(
        second.contains(" Cards hidden: never\n")
            && second.contains(" Mouse hook: no mouse events this game\n")
    );
    let names = names(&dir);
    assert!(names.iter().all(|n| !n.starts_with("game-")), "no game log: {names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_new_reader_lines_read_as_planned() {
    let dir = logs_dir("run-reader-lines");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    // A pixel "no", then a click outside every frame as the cards come back: the next look
    // reads them and applies the held click.
    ocr.0.borrow_mut().clear();
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 0, 400);
    env.clicks = vec![(10, 10)];
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 400, 1_000);
    let game = this_game(&dir);
    assert!(
        game.contains(
            "Click outside the cards at x 0.005, y 0.009 of the game window, made while they were out of view"
        ),
        "{game}"
    );
    // The same, with a click on card 2: the cards stay, so it wasn't the pick.
    ocr.0.borrow_mut().clear();
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 1_000, 1_600);
    env.clicks = vec![(960, 450)];
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 1_600, 5_000);
    let game = this_game(&dir);
    assert!(
        game.contains(
            "Clicked card 2 at x 0.500, y 0.417 of the game window, made while they were out of view\n"
        ),
        "{game}"
    );
    assert!(game.contains("The cards stayed after the click on card 2: it wasn't the pick"), "{game}");
    // The game ends with the hook having seen nothing.
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 5_000, 7_000);
    let game = this_game(&dir);
    assert!(game.contains("Mouse hook: no mouse events this game"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_without_a_hide_says_so() {
    let dir = logs_dir("run-hidden-never");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert!(this_game(&dir).contains("Cards hidden: never"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_followed_by_other_cards_are_an_unknown_pick_before_the_new_cards() {
    let dir = logs_dir("run-hidden-next");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let at = hide(&mut r, &mut env, &ocr, t0, 0);
    // `pack()` holds only names 1–4: another screen is those names in other slots.
    *ocr.0.borrow_mut() =
        vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5), line("Sneakerhead", 0.74)];
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 400);
    let game = this_game(&dir);
    assert!(game.find("unknown pick").expect(&game) < game.rfind("Cards: ").unwrap(), "{game}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicks_outside_the_cards_say_where_they_landed_five_times_a_screen() {
    let dir = logs_dir("run-outside");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    // Under the right card (its click area ends at y 707 at 1080p): 1301/1920, 712/1080; then
    // five more.
    env.clicks = vec![(1301, 712), (10, 10), (20, 10), (30, 10), (40, 10), (50, 10), (60, 10)];
    tick_until(&mut r, &mut env, t0, 0, 300);
    let game = this_game(&dir);
    assert!(game.contains("Click outside the cards at x 0.678, y 0.659 of the game window"), "{game}");
    assert_eq!(game.matches("Click outside the cards").count(), 5, "{game}");
    env.clicks = vec![(960, 450)];
    tick_until(&mut r, &mut env, t0, 300, 500);
    ocr.0.borrow_mut().clear();
    close_cards(&mut r, &mut env, t0, 500);
    let game = this_game(&dir);
    let more = game.find("…and 2 more clicks outside the cards").expect(&game);
    assert!(more < game.find("Picked Sneakerhead").expect(&game), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_a_card_s_edge_chooses_it() {
    let dir = logs_dir("run-card-edge");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    // The middle card's top-left and bottom-right corners at 1080p: on the card (800–1120 by
    // 180–707), outside the frame its marks sit in (811–1109 by 227–691).
    env.clicks = vec![(805, 185), (1115, 700)];
    tick_until(&mut r, &mut env, t0, 0, 300);
    ocr.0.borrow_mut().clear();
    close_cards(&mut r, &mut env, t0, 300);
    let game = this_game(&dir);
    assert_eq!(game.matches("Clicked card 2").count(), 2, "{game}");
    assert!(
        game.contains(
            "Clicked card 2 at x 0.581, y 0.648 of the game window; card 2 was clicked 0 looks before (0 read, \
             0 unread, 0 without cards)\n"
        ),
        "{game}"
    );
    assert!(!game.contains("Click outside the cards"), "{game}");
    assert!(game.contains("Picked Sneakerhead"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn card_clicks_say_where_they_landed_and_how_they_were_made() {
    let t0 = Instant::now();
    // In view: card 1's center, 592/1920 and 450/1080 of the game window.
    let dir = logs_dir("run-click-in-view");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    env.clicks = vec![(592, 450)];
    tick_until(&mut r, &mut env, t0, 0, 200);
    let game = this_game(&dir);
    assert!(game.contains("Clicked card 1 at x 0.308, y 0.417 of the game window\n"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
    // After an unread look (a tooltip over the titles: one name read), card 3's center.
    let dir = logs_dir("run-click-unread");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let (cards, w, h) = capture_of(&screen_with_cards(true));
    env.screen = Some(retitled(&cards, w, h, 255));
    *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.5)];
    tick_until(&mut r, &mut env, t0, 0, 200);
    env.clicks = vec![(1328, 450)];
    tick_until(&mut r, &mut env, t0, 200, 400);
    let game = this_game(&dir);
    assert!(
        game.contains("Clicked card 3 at x 0.692, y 0.417 of the game window, with the cards unread\n"),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_the_shop_after_a_pick_doesnt_change_it() {
    // Dead: card 1 clicked, the cards go, a look the pixel check passes but can't read, the HUD's
    // gold clicked (not held, so that look came first), the shop over the cards, an item clicked
    // where card 2 was. The game took card 1.
    let dir = logs_dir("run-shop-after-pick");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    env.clicks = vec![(592, 450)];
    tick_until(&mut r, &mut env, t0, 0, 200); // the click's look still reads them
    ocr.0.borrow_mut().clear();
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 200, 600); // two looks without them
    // The shop: the pixel check passes it, and it has no augment names.
    let (cards, w, h) = capture_of(&screen_with_cards(true));
    env.screen = Some(retitled(&cards, w, h, 255));
    tick_until(&mut r, &mut env, t0, 600, 800);
    env.clicks = vec![(1200, 1053)];
    tick_until(&mut r, &mut env, t0, 800, 1_000);
    env.clicks = vec![(960, 450)];
    tick_until(&mut r, &mut env, t0, 1_000, 1_200);
    close_cards(&mut r, &mut env, t0, 1_200);
    let game = this_game(&dir);
    assert!(game.contains("Click outside the cards at x 0.625, y 0.975 of the game window\n"), "{game}");
    assert!(
        game.contains(
            "Clicked card 2 at x 0.500, y 0.417 of the game window, with the cards unread: card 1, clicked 5 \
             looks before (1 read, 2 unread, 2 without cards), stays chosen\n"
        ),
        "{game}"
    );
    assert!(game.contains("Picked Mystic Punch"), "{game}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_card_read_late_is_logged_once() {
    // Smolder's 23:10:35 screen: one card unread at first.
    let dir = logs_dir("run-read-late");
    let ocr = Script(std::cell::RefCell::new(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    assert!(this_game(&dir).contains("| (unread)"));
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    tick_until(&mut r, &mut env, t0, 0, 12_000);
    assert_eq!(this_game(&dir).matches("Card 3 read: Symphony of War").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reads_the_cards_tracks_a_click_and_records_the_pick() {
    let dir = logs_dir("pick");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut rated = pack();
    rated.rates = [(1, vec![5420, 4980, 0, 5130])].into_iter().collect();
    let mut r = Runner::new(&ocr, rated, &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    let (cards, _, _) = capture_of(&screen_with_cards(true));
    let (empty, _, _) = capture_of(&screen_with_cards(false));
    env.screen = Some(cards);
    // Level 3: a pick is due, so the reader looks right away; the cards are up, so it looks
    // again in a fifth of a second.
    assert_eq!(r.tick(&mut env, t0), ms(t0, 200));
    assert_eq!(r.status(), Status::ReadingCards);
    assert!(env.listening);
    env.clicks = vec![(960, 450), (960, 760)];
    r.tick(&mut env, ms(t0, 200));
    env.screen = Some(empty);
    for at in [400, 600, 800, 1000] {
        r.tick(&mut env, ms(t0, at));
        assert!(env.listening, "under a second without cards can be a flicker or a reroll's flip");
    }
    r.tick(&mut env, ms(t0, 1200));
    assert!(!env.listening);
    assert_eq!(r.status(), Status::InGame);
    let game = this_game(&dir);
    for line in [
        "Cards: S 54.2% Mystic Punch | B 49.8% Sneakerhead | few games Symphony of War",
        "Clicked card 2",
        "Picked Sneakerhead",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert_eq!(game.matches("Clicked card").count(), 1, "the reroll button is outside the frames");
    // Picked at 1.2 s: a look every half second for the 4 s after it, then none (the next wake is
    // the 2 s polls').
    assert_eq!(r.tick(&mut env, ms(t0, 2000)), ms(t0, 2500));
    assert_eq!(r.tick(&mut env, ms(t0, 5200)), ms(t0, 7200));
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 8000));
    let game = this_game(&dir);
    // Level 3's, the six while the cards were up or closing, and the one after the pick.
    assert!(game.contains("Card reader: 8 looks ("), "{game}");
    assert!(game.contains("), 1 of them read text ("), "{game}");
    assert!(
        game.contains(
            "Card reader in 0.1 min of game: level 3 1 look, cards 1× after 0 s; pick level 0; death with a \
             pick owed 0; after a pick 1; level-up while dead 0; after a missed look 0; hidden cards 0; \
             death check 0; hidden cards with no pick owed 0; can't tell 0; cards up 6"
        ),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_clears_the_click_and_a_close_without_a_choice_is_unknown() {
    let dir = logs_dir("reroll");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    env.clicks = vec![(960, 450)];
    r.tick(&mut env, ms(t0, 500));
    // The middle card rerolls. The band memo trusts a read for 10 s, then reads again.
    *ocr.0.borrow_mut() =
        vec![line("Mystic Punch", 0.26), line("Blade Waltz", 0.5), line("Symphony of War", 0.74)];
    r.tick(&mut env, ms(t0, 11_000));
    // Hidden with no card chosen, then another screen: the hidden one was an unknown pick.
    let at = hide(&mut r, &mut env, &ocr, t0, 11_000);
    *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 500);
    let game = this_game(&dir);
    for line in [
        "Clicked card 2",
        "Reroll, card 2: Sneakerhead -> Blade Waltz. Cards: S Mystic Punch | A Blade Waltz | few games Symphony of War",
        "Card 2 changed after the click: it was a reroll",
        "Cards closed without a click on a card (1 click elsewhere): unknown pick",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn play_styles_add_notes_the_lines_above_the_cards_and_what_to_buy_while_dead() {
    // On a client where the pick block can't clear the cards, so the lines go above them.
    let client = LINES_CLIENT;
    let dir = logs_dir("styles");
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    // Level 7: new cards (only Sneakerhead was on the last screen, so it's a new one), and
    // Mystic Punch has started the loop.
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    let level7 = 2000.max(at + 200);
    for step in 0..3 {
        r.tick(&mut env, ms(t0, level7 + step * 200));
    }
    env.build(7, true);
    r.tick(&mut env, ms(t0, level7 + 2000));
    r.tick(&mut env, ms(t0, level7 + 4000)); // still dead: said once
    let game = this_game(&dir);
    for line in [
        "Live stats: abilityHaste, critChance",
        "Cards: S Mystic Punch, unlocks Punch loop | B Sneakerhead | few games Symphony of War",
        "Picked Mystic Punch",
        "Cards: B Sneakerhead, +60 haste → 145 / 135 | A Blade Waltz | (unread)",
        "Above the cards: Punch loop: Weave autos between spells. / haste 85 / 135 · Q 2.2 s, W 7.6 s",
        "Dead: Punch loop · haste 85 / 135; buy Malignance",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert_eq!(game.matches("Live stats:").count(), 1);
    assert_eq!(game.matches("Dead:").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dead_line_after_a_leaning_pick_says_so() {
    // On a client where the pick block can't clear the cards, so the lines go above them.
    let client = LINES_CLIENT;
    let dir = logs_dir("leans");
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut leaning = styles();
    let build = |family, cards: Vec<i64>| BuildOption {
        family,
        items: vec![3118],
        next: vec![],
        sets: vec![],
        cards,
        starters: vec![],
    };
    leaning.champions.get_mut(&1).unwrap().builds =
        vec![build(Family::Ap, vec![1]), build(Family::Tank, vec![2])];
    r.swap_styles(leaning, "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    // Level 7: new cards (only Sneakerhead was on the last screen, so it's a new one), and
    // Mystic Punch has started the loop.
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(&env, true));
    let level7 = 2000.max(at + 200);
    for step in 0..3 {
        r.tick(&mut env, ms(t0, level7 + step * 200));
    }
    env.build(7, true);
    r.tick(&mut env, ms(t0, level7 + 2000));
    r.tick(&mut env, ms(t0, level7 + 4000)); // still dead: said once
    let game = this_game(&dir);
    for line in ["Picked Mystic Punch", "Dead: Punch loop · haste 85 / 135 (picks lean AP 1); buy Malignance"]
    {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert_eq!(game.matches("Dead:").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_card_reasons_add_why_a_card_stands_out_on_your_champion() {
    let dir = logs_dir("reasons");
    let ocr =
        FakeOcr(Some(vec![line("Eureka", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]));
    let t0 = Instant::now();
    // Eureka, at S for Annie, has a line in the built-in reasons.
    let mut eureka = pack();
    eureka.augments.push(Augment { id: 1030, name: "Eureka".into(), rarity: Rarity::Gold, tags: vec![] });
    eureka.tiers.insert(1, "SB?AS".into());
    let reasons = crate::built_in_reasons();
    let why = reasons.strong(1, 1030).expect("a line for Eureka on Annie").to_string();
    let mut r = Runner::new(&ocr, eureka, &dir, t0);
    r.swap_styles(styles(), "built in", &[]);
    r.swap_reasons(reasons, "built in");
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    let game = this_game(&dir);
    let line = format!("Cards: S Eureka, {why} | B Sneakerhead | few games Symphony of War");
    assert!(game.contains(&line), "{line:?} in\n{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_stats_wait_for_an_answer_that_has_them() {
    let dir = logs_dir("stats-wait");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 2000));
    env.build(3, false);
    r.tick(&mut env, ms(t0, 4000));
    r.tick(&mut env, ms(t0, 6000));
    let game = this_game(&dir);
    assert_eq!(game.matches("Live stats: none yet").count(), 1, "{game}");
    assert_eq!(game.matches("Live stats: abilityHaste, critChance").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On `client`, new cards well over ten seconds after the game's last answer: no numbers, above
/// the cards or in the pick block.
fn a_stale_build(client: Rect) {
    let block = client == CLIENT;
    let dir = logs_dir(&format!("stale-{}", client.w));
    let ocr = Script(std::cell::RefCell::new(read_on(
        client,
        vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)],
    )));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    at_client(&mut env, client, true);
    r.tick(&mut env, t0);
    click_card(&mut env, client, 0);
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    // The game stops answering; new cards come up well over ten seconds after the last answer.
    env.live = Some((500, String::new()));
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.screen = Some(screen_of(&env, true));
    let later = at + 20_000;
    for step in 0..3 {
        r.tick(&mut env, ms(t0, later + step * 200));
    }
    let game = this_game(&dir);
    assert!(game.contains("Cards: B Sneakerhead, builds Punch loop (2 of 2) | A Blade Waltz"), "{game}");
    assert!(!game.contains("+60 haste → 145"), "{game}");
    let said = if block { "Plan on the left:" } else { "Above the cards:" };
    let lines: Vec<&str> = game.lines().filter(|l| l.contains(said)).collect();
    assert!(!lines.is_empty(), "the lines are logged: {game}");
    for l in lines {
        assert!(!l.contains("haste"), "{l}");
    }
    if block {
        // The block stays, from the build kept this game: Punch loop's tracker, its progress row
        // there and empty, and no cooldowns.
        let pick = r.overlay().pick.expect("the pick block");
        assert_eq!((pick.fresh, pick.maxed, pick.cooldowns.len()), (false, None, 0));
        let c = pick.combo.expect("the tracker, from the kept build");
        assert_eq!(c.title, "Punch loop");
        let empty = matches!(&c.track, Some(augur_core::combo::Track::Stat { label, now, target, .. })
            if label.is_empty() && now.is_empty() && target.is_empty());
        assert!(empty, "{:?}", c.track);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_build_older_than_ten_seconds_shows_no_numbers() {
    a_stale_build(LINES_CLIENT);
}

#[test]
fn in_the_pick_block_a_build_older_than_ten_seconds_keeps_the_tracker_and_shows_no_numbers() {
    a_stale_build(CLIENT);
}

#[test]
fn saved_card_images_are_removed_at_startup_and_when_a_game_ends() {
    let dir = logs_dir("clear-bands");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["band-001.png", "band-002.png"] {
        std::fs::write(dir.join(name), "x").unwrap();
    }
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    assert!(!dir.join("band-001.png").exists(), "leftovers from an earlier run go at startup");
    assert!(read_log(&dir, "augur.log").contains("Removed 2 saved card images"));
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    r.tick(&mut env, t0);
    std::fs::write(dir.join("band-003.png"), "x").unwrap();
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 2000));
    assert!(!dir.join("band-003.png").exists(), "this game's images go when it ends");
    let game = this_game(&dir);
    assert!(game.contains("Removed 1 saved card image"), "{game}");
    assert!(!game.contains("Removed 1 saved card images"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn four_cards_are_shown_and_their_fourth_frame_takes_a_click() {
    let dir = logs_dir("four");
    let ocr = FakeOcr(Some(vec![
        line("Mystic Punch", 0.141),
        line("Sneakerhead", 0.38),
        line("Symphony of War", 0.62),
        line("Blade Waltz", 0.859),
    ]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    env.clicks = vec![(1512, 450)];
    r.tick(&mut env, ms(t0, 500));
    close_cards(&mut r, &mut env, t0, 500);
    let game = this_game(&dir);
    for line in [
        "Cards: S Mystic Punch | B Sneakerhead | few games Symphony of War | A Blade Waltz",
        "Clicked card 4",
        "Picked Blade Waltz",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicks_made_while_league_is_behind_are_dropped() {
    let dir = logs_dir("background");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    let front = env.window;
    env.window = front.map(|w| Window { foreground: false, ..w });
    env.clicks = vec![(960, 450)];
    r.tick(&mut env, ms(t0, 500));
    env.window = front;
    close_cards(&mut r, &mut env, t0, 500);
    let game = this_game(&dir);
    assert!(game.contains("Cards hidden with no card clicked (0 clicks elsewhere): not a pick"), "{game}");
    assert!(!game.contains("Clicked card"), "{game}");
    assert_eq!(r.game.tracker.picks(), &[]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn says_once_per_game_that_the_mouse_hook_was_refused() {
    let dir = logs_dir("hook");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { refuse_hook: true, ..FakeEnv::default() };
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    let at = close_cards(&mut r, &mut env, t0, 0);
    assert!(!r.game.tracker.cards_up(), "the cards hidden");
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    // Hidden cards keep the cards-up pace for a while.
    r.tick(&mut env, ms(t0, at + 500));
    assert!(r.game.tracker.cards_up(), "the same cards back");
    let game = this_game(&dir);
    let line = "The mouse hook was refused, so picks will be unknown, and a card left unread shows no mark until it reads";
    assert_eq!(game.matches(line).count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn says_once_per_game_that_a_full_read_found_cards_the_pixel_check_missed() {
    let dir = logs_dir("pixel-missed");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    // Cards up that the pixel check doesn't see.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    let mut now = t0;
    while now < ms(t0, 29_000) {
        now = r.tick(&mut env, now);
    }
    assert!(!r.game.tracker.cards_up());
    while now < ms(t0, 31_000) {
        now = r.tick(&mut env, now);
    }
    assert!(r.game.tracker.cards_up(), "the full read at 30 s found them");
    // They close; then another screen the pixel check misses.
    ocr.0.borrow_mut().clear();
    while now < ms(t0, 50_000) {
        now = r.tick(&mut env, now);
    }
    assert!(!r.game.tracker.cards_up());
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    while now < ms(t0, 85_000) {
        now = r.tick(&mut env, now);
    }
    assert!(r.game.tracker.cards_up(), "the next full read found them too");
    let said = "Cards read though the pixel check missed them";
    let game = this_game(&dir);
    assert_eq!(game.matches(said).count(), 1, "{game}");
    // The game ends and another starts, on the same screen: said again, once.
    env.session("EndOfGame", 2400, 77);
    while now < ms(t0, 90_000) {
        now = r.tick(&mut env, now);
    }
    env.session("InProgress", 2400, 78);
    while now < ms(t0, 130_000) {
        now = r.tick(&mut env, now);
    }
    assert!(r.game.tracker.cards_up(), "the second game's full read found them");
    let games = read_log(&dir, "augur.log").matches(" Mayhem game started\n").count();
    assert_eq!(games, 2);
    let second = this_game(&dir);
    assert_eq!(second.matches(said).count(), 1, "{second}");
}

#[test]
fn the_unknown_pick_line_counts_the_clicks_outside_the_cards() {
    let dir = logs_dir("clicks");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    env.clicks = vec![(960, 760), (100, 100)];
    r.tick(&mut env, ms(t0, 500));
    // Hidden with no card clicked, then another screen.
    let at = hide(&mut r, &mut env, &ocr, t0, 500);
    *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 500);
    let game = this_game(&dir);
    assert!(
        game.contains("Cards closed without a click on a card (2 clicks elsewhere): unknown pick"),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_card_reading_off_augur_follows_the_game_without_capturing() {
    // Windows has no English OCR: the game, the overlay and the logs go on; no card is read.
    let dir = logs_dir("run-reading-off");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    assert!(!r.view().reading_off, "on only when asked");
    r.reading_off();
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 5_000);
    assert_eq!(looks(&env), 0, "no capture");
    assert!(!env.listening && !r.game.tracker.cards_up());
    assert_eq!(r.status(), Status::InGame);
    assert!(r.view().reading_off);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Card reading is off: Windows has no English OCR").count(), 1, "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_older_augur_exe_sets_the_main_window_s_notice_and_says_one_line_for_it() {
    let ocr = three_cards();
    let t0 = Instant::now();
    let told =
        format!("Launcher notice: the main window asks for augur.exe v{} or later", crate::LAUNCHER_WANTED);
    for (i, (var, old)) in
        [(None, false), (Some("0.6.10"), true), (Some("0.7.10"), false)].into_iter().enumerate()
    {
        let dir = logs_dir(&format!("run-launcher-notice-{i}"));
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        assert!(!r.view().old_launcher, "{var:?}: nothing until it's told");
        r.say_launcher(var.map(OsString::from));
        assert_eq!(r.view().old_launcher, old, "{var:?}");
        let augur = read_log(&dir, "augur.log");
        assert_eq!(augur.matches("Launcher: ").count(), 1, "{var:?}: {augur}");
        assert_eq!(augur.matches(&told).count(), usize::from(old), "{var:?}: {augur}");
    }
}

#[test]
fn a_full_read_that_finds_nothing_counts_as_reading_text() {
    // No cards for 30 s: the full read runs OCR and finds nothing.
    let dir = logs_dir("run-full-read-count");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 0, 31_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 31_000, 32_000);
    let game = this_game(&dir);
    assert!(game.contains("), 1 of them read text ("), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_game_s_end_puts_a_slow_capture_under_capture() {
    let dir = logs_dir("capture-time");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // Each capture takes 20 ms; the rest of a look, with nothing on screen, far less.
    let mut env =
        FakeEnv { lock: Some(lock()), capture_takes: Duration::from_millis(20), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 4_000, 10_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    let game = this_game(&dir);
    let line = game.lines().find_map(|l| l.find("Card reader time: ").map(|at| &l[at..])).expect(&game);
    let average = |what: &str| -> f64 {
        let after = line.split(&format!("{what} ")).nth(1).expect(line);
        after.split(' ').next().and_then(|n| n.parse().ok()).expect(line)
    };
    assert!(average("capture") >= 20.0, "{line}");
    assert!(average("check") < 20.0, "{line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_game_does_not_start_with_the_last_game_s_capture_failure() {
    // A game that ended while captures failed (the lock screen, say).
    let dir = logs_dir("run-capture-reset");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.screen = None;
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert!(this_game(&dir).contains("Capture failed"));
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 2_000, 4_000);
    // Captures work again before the next game.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    let mut at = 4_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    let game = this_game(&dir);
    assert!(game.contains("Mayhem game started"), "{game}");
    assert!(!game.contains("Capture failed") && !game.contains("Capture working again"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_window_too_small_for_a_capture_area_is_a_failed_capture_not_a_look() {
    // As the real capture refuses such an area: the fake one would capture it.
    let dir = logs_dir("run-capture-no-area");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 0, h: 1080 }, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert!(!env.asked.iter().any(|a| a == "capture"), "{:?}", env.asked);
    assert!(r.game.tracker.slots().is_none(), "no cards read from it");
    let game = this_game(&dir);
    assert_eq!(game.matches("Capture failed").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failing_captures_while_hidden_keep_the_slow_pace() {
    // Captures fail in the middle of a hide (the lock screen) while the player clicks away.
    let dir = logs_dir("run-hidden-failing");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    let hidden = hide(&mut r, &mut env, &ocr, t0, 0);
    assert!(r.game.tracker.hidden() && env.listening);
    env.screen = None;
    // A click before every pass, at least every 100 ms, for 16 s.
    let (mut at, mut tries) = (hidden, Vec::new());
    while at < hidden + 16_000 {
        env.clicks = vec![(100, 100)];
        let before = looks(&env);
        let next = r.tick(&mut env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        if looks(&env) > before {
            tries.push(at);
        }
        at = next.clamp(at + 1, at + 100);
    }
    // From 6 s on, captures have failed for longer than `FAILING_SLOW`: a try each heartbeat.
    let late = tries.iter().filter(|t| **t >= hidden + 6_000).count();
    assert!(late <= 8, "{late} capture tries in 10 s: {tries:?}");
    // Without clicks, the loop wakes for its own reasons only, not every 50 ms.
    env.clicks.clear();
    let wakes = tick_until(&mut r, &mut env, t0, at, at + 3_000);
    assert!(wakes.len() < 15, "{} wakes in 3 s: {wakes:?}", wakes.len());
    assert!(r.game.tracker.hidden() && env.listening, "the hook stays on");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_card_reading_off_each_game_s_start_says_so_in_augur_log() {
    // augur.log has the startup line once a run, and this one at each game's start.
    for off in [true, false] {
        let dir = logs_dir(if off { "run-reading-off-game-log" } else { "run-reading-on-game-log" });
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        if off {
            r.reading_off();
        }
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        tick_until(&mut r, &mut env, t0, 0, 2_000);
        let augur = read_log(&dir, "augur.log");
        let started = augur.find(" Mayhem game started\n").expect(&augur);
        let off_at = augur.find(" Card reader: off (no English OCR)\n");
        assert_eq!(augur.matches("Card reader: off (no English OCR)").count(), usize::from(off), "{augur}");
        assert!(off_at.is_none_or(|at| at > started), "said in the game: {augur}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn an_unread_cards_line_names_what_ocr_read_in_its_column_top_to_bottom() {
    // Three cards in a 1080p capture: card 2's column holds a title read in two lines (listed out
    // of order). A line of card 1, and one under the title band, are not in it.
    let at = |text: &str, x: f32, y: f32| Line { text: text.into(), x, y, h: 0.03 };
    let lines = [
        at("Down", 0.5, 0.44),
        at("Mystic Punch", 0.26, 0.44),
        at("Take'em Down Down", 0.5, 0.405),
        at("Gain 10 Ability Haste", 0.5, 0.70),
    ];
    assert_eq!(
        unread_slot_line(1, &lines, Layout::Three, 1536, 712),
        "Card 2 still unread after 3 s; read there: \"Take'em Down Down\" (y 0.405), \"Down\" (y 0.440)"
    );
    assert_eq!(
        unread_slot_line(2, &lines, Layout::Three, 1536, 712),
        "Card 3 still unread after 3 s; nothing read there"
    );
    // A title the band and the whole capture both read shows once.
    let twice = [at("Take'em Down Down", 0.5, 0.405), at("Take'em Down Down", 0.502, 0.406)];
    assert_eq!(
        unread_slot_line(1, &twice, Layout::Three, 1536, 712),
        "Card 2 still unread after 3 s; read there: \"Take'em Down Down\" (y 0.405)"
    );
    // The combo tracker's line at the left edge, level with the titles, is no card's.
    let tracker = [at("Back To Basics chain", 0.03, 0.44)];
    assert_eq!(
        unread_slot_line(0, &tracker, Layout::Three, 1536, 712),
        "Card 1 still unread after 3 s; nothing read there"
    );
    // On four cards the same place is card 2's too (0.38 is its slot).
    let four = [at("Take'em Down Down", 0.38, 0.405), at("Upgrade Infinity Edge", 0.14, 0.44)];
    assert_eq!(
        unread_slot_line(1, &four, Layout::Four, 1536, 712),
        "Card 2 still unread after 3 s; read there: \"Take'em Down Down\" (y 0.405)"
    );
}

#[test]
fn an_unread_cards_line_is_bounded() {
    // A garbled read can't flood the log: each text is cut to 40 characters (letters, not bytes),
    // and at most four lines show.
    let text = |i: usize| format!("{i}{}", "Ωx".repeat(100));
    let lines: Vec<Line> =
        (0..6).map(|i| Line { text: text(i), x: 0.5, y: 0.35 + 0.03 * i as f32, h: 0.03 }).collect();
    let said = unread_slot_line(1, &lines, Layout::Three, 1536, 712);
    for i in 0..4 {
        let cut: String = text(i).chars().take(40).collect();
        assert!(said.contains(&format!("\"{cut}…\"")), "line {i}: {said}");
    }
    assert!(!said.contains("\"4"), "{said}");
    assert!(said.ends_with(", +2 more"), "{said}");
    assert!(said.chars().count() < 300, "{} letters: {said}", said.chars().count());
}

#[test]
fn the_hook_hears_unless_the_cursor_moved_and_it_counted_nothing() {
    let (a, b) = ((10, 10), (11, 10));
    assert!(hears(None, Some((a, 5))), "a first ask has nothing to compare");
    assert!(hears(Some((a, 5)), Some((a, 5))), "a still mouse");
    assert!(hears(Some((a, 5)), Some((b, 9))), "a move it counted");
    assert!(!hears(Some((a, 5)), Some((b, 5))), "a move it didn't count: deaf");
    assert!(hears(Some((a, 5)), None), "no cursor to read: no say");
}

#[test]
fn one_ask_that_saw_the_cursor_move_with_no_count_is_not_deaf_and_two_in_a_row_are() {
    let mut h = Hearing::default();
    // A move the hook counted before Windows placed the cursor: the old cursor with the new count,
    // then the new cursor with the same count, then still.
    assert!(h.ask(Some(((10, 10), 6))));
    assert!(h.ask(Some(((11, 10), 6))), "one such ask: the cursor caught up");
    assert!(h.ask(Some(((11, 10), 6))), "still");
    // Deaf, the mouse moving: the second such ask in a row.
    assert!(h.ask(Some(((12, 10), 6))));
    assert!(!h.ask(Some(((13, 10), 6))), "deaf");
    // A start or a stop forgets: nothing to compare.
    let mut h = Hearing::default();
    assert!(h.ask(Some(((14, 10), 6))));
}

const RESTARTED: &str = "The mouse hook heard nothing while the mouse moved, so it was started again";

/// A game of two card screens, Mystic Punch picked on the first after a second's read, with the
/// mouse `moving` or still and the hook `deaf` or not, to its end: the hook's starts and the game.
/// Each caller names its own logs folder: tests run side by side in one process.
fn two_screens(name: &str, moving: bool, deaf: bool) -> (u32, String) {
    let dir = logs_dir(&format!("hook-{name}"));
    let ocr = Script(std::cell::RefCell::new(read_on(CLIENT, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { mouse_moving: moving, hook_deaf: deaf, ..FakeEnv::default() };
    overlay_game(&mut r, &mut env, true, false);
    tick_until(&mut r, &mut env, t0, 0, 1_000);
    let t1 = ms(t0, 1_000);
    let at = to_level7(&mut r, &mut env, &ocr, t1, CLIENT);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t1, at, at + 2_000);
    (env.hook_starts, this_game(&dir))
}

#[test]
fn a_hook_that_stops_hearing_is_started_again_once_a_screen_said_once_a_game_and_counted() {
    let (hearing, game) = two_screens("restart-hearing", true, false);
    assert!(!game.contains("started again"), "{game}");
    let (deaf, game) = two_screens("restart-deaf", true, true);
    assert_eq!(game.matches(RESTARTED).count(), 1, "the game's first restart only: {game}");
    assert_eq!(deaf, hearing + 2, "once on each screen, however many looks");
    assert!(game.contains("Mouse hook: no mouse events this game; started again 2 times\n"), "{game}");
}

#[test]
fn a_hook_that_hears_nothing_while_the_mouse_is_still_is_never_started_again() {
    // A player reading the cards with the mouse still: a hook that counts nothing then is no fault.
    // (The refused restart's test is this with the mouse moving: there the hook is started again.)
    let dir = logs_dir("hook-still");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { hook_deaf: true, ..FakeEnv::default() };
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(r.game.tracker.cards_up());
    assert_eq!(env.hook_starts, 1, "started once, as the cards came up");
    assert!(!this_game(&dir).contains("started again"));
}

#[test]
fn a_restart_windows_refuses_says_the_hook_was_refused_once_and_counts_it() {
    let dir = logs_dir("hook-deaf-refused");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { mouse_moving: true, hook_deaf: true, ..FakeEnv::default() };
    in_mayhem_game(&mut env);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    env.refuse_hook = true; // the next start is refused
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 3_000, 5_000);
    let game = this_game(&dir);
    assert_eq!(game.matches(RESTARTED).count(), 1, "{game}");
    assert_eq!(game.matches("The mouse hook was refused").count(), 1, "{game}");
    assert!(game.contains("; started again 1 time\n"), "{game}");
}

/// Cards up with the mouse moving and the hook deaf, and a click on the middle card put in during
/// capture `click_at`: how many captures there were by the look that started the hook again, and
/// the picks once the cards close.
fn deaf_screen_clicked(name: &str, click_at: Option<usize>) -> (usize, Vec<Pick>) {
    let dir = logs_dir(name);
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
    (env.mouse_moving, env.hook_deaf) = (true, true);
    env.click_on_capture = click_at.map(|n| (n, (960, 450)));
    let (mut at, mut restart) = (0, None);
    while restart.is_none() && at < 5_000 {
        at += 100;
        tick_at(&mut r, &mut env, ms(t0, at));
        if env.hook_starts == 2 {
            restart = Some(looks(&env));
        }
    }
    ocr.0.borrow_mut().clear();
    close_cards(&mut r, &mut env, t0, at);
    (restart.expect("started again"), r.game.tracker.picks().to_vec())
}

#[test]
fn a_click_during_the_look_that_starts_the_hook_again_still_counts() {
    // The stopped hook's clicks go with it: the restart keeps the one made while that look ran.
    let (restart, _) = deaf_screen_clicked("hook-restart-unclicked", None);
    let (again, picks) = deaf_screen_clicked("hook-restart-clicked", Some(restart));
    assert_eq!(again, restart);
    assert_eq!(picks, vec![Pick::Known(2)]);
}
