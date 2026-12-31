use super::*;
use crate::watch::tests::{bands_differ, retitled};
use augur_core::settings::{CardLook, Choice};

#[test]
fn the_game_loop_publishes_only_changes() {
    let view = |champion: &str| View {
        status: Status::WaitingForLeague,
        champion: Some(champion.to_string()),
        data: String::new(),
        logs_on: true,
        cleared: 0,
        reading_off: false,
        old_launcher: false,
    };
    let mut shown = None;
    let published = std::cell::RefCell::new(Vec::new());
    let mut publish = |v: &View| published.borrow_mut().push(v.clone());
    assert!(publish_changed(&mut shown, view("Ahri"), &mut publish));
    assert!(!publish_changed(&mut shown, view("Ahri"), &mut publish));
    assert_eq!(published.borrow().len(), 1);
    assert!(publish_changed(&mut shown, view("Zed"), &mut publish));
    assert_eq!(published.borrow().len(), 2);
    assert_eq!(published.borrow()[1].champion.as_deref(), Some("Zed"));
}

#[test]
fn the_overlay_window_is_undrawn_when_no_pass_follows_a_publish_for_five_seconds() {
    let t = Instant::now();
    assert!(!overlay_undrawn(None, None, ms(t, 60_000)), "nothing to draw was published");
    assert!(!overlay_undrawn(Some(t), None, ms(t, 4_999)));
    assert!(overlay_undrawn(Some(t), None, ms(t, 5_000)), "no pass at all");
    assert_eq!(OVERLAY_UNDRAWN, Duration::from_secs(5));
    // A pass after the publish: drawn, however long the overlay then stays the same.
    assert!(!overlay_undrawn(Some(t), Some(t), ms(t, 60_000)));
    assert!(!overlay_undrawn(Some(t), Some(ms(t, 20)), ms(t, 60_000)));
    // Passes only before the publish.
    assert!(!overlay_undrawn(Some(ms(t, 1_000)), Some(ms(t, 900)), ms(t, 5_999)));
    assert!(overlay_undrawn(Some(ms(t, 1_000)), Some(ms(t, 900)), ms(t, 6_000)));
}

#[test]
fn the_overlay_marks_each_card_on_its_client_area_frame_with_the_logged_note() {
    let dir = logs_dir("overlay-cards");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    let game = this_game(&dir);
    let logged = "Cards: S Mystic Punch, unlocks Punch loop | B Sneakerhead | few games Symphony of War";
    assert!(game.contains(logged), "{game}");
    let o = r.overlay();
    assert_eq!(o.client, CLIENT);
    let frames: Vec<i32> = o.cards.iter().map(|c| c.frame.x).collect();
    assert_eq!(frames, vec![443, 811, 1179], "from the client area's corner, not the screen's");
    let grades: Vec<Grade> = o.cards.iter().map(|c| c.grade).collect();
    assert_eq!(grades, vec![Grade::Letter('S'), Grade::Letter('B'), Grade::FewGames]);
    let notes: Vec<Option<&str>> = o.cards.iter().map(|c| c.note.as_deref()).collect();
    assert_eq!(notes, vec![Some("Unlocks Punch loop"), None, None]);
    assert!(o.combo.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_offered_card_that_unlocks_an_archmage_loop_shows_and_logs_its_target() {
    let dir = logs_dir("overlay-offer-target");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, archmage_pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    // Punch loop with Archmage in its core and no row for Annie: Mystic Punch unlocks it at 220.
    r.swap_styles(no_target_styles(), "built in", &[]);
    r.tick(&mut env, t0);
    let game = this_game(&dir);
    let logged =
        "Cards: S Mystic Punch, unlocks Punch loop · haste 220 | B Sneakerhead | few games Symphony of War";
    assert!(game.contains(logged), "{game}");
    let notes: Vec<Option<String>> = r.overlay().cards.iter().map(|c| c.note.clone()).collect();
    assert_eq!(notes, vec![Some("Unlocks Punch loop · haste 220".into()), None, None]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_overlay_is_empty_with_league_behind_in_fullscreen_or_without_a_window() {
    let dir = logs_dir("overlay-empty");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    env.window = Some(Window { rect: CLIENT, foreground: false });
    r.tick(&mut env, ms(t0, 200));
    assert!(r.game.tracker.cards_up(), "the cards are still up behind");
    assert_eq!(r.overlay(), Overlay::default(), "League behind");
    env.window = None;
    r.tick(&mut env, ms(t0, 400));
    assert_eq!(r.overlay(), Overlay::default(), "no game window");
    env.window = Some(Window { rect: CLIENT, foreground: true });
    r.tick(&mut env, ms(t0, 600));
    assert_eq!(r.overlay().cards.len(), 3, "back in front");
    r.fullscreen = true;
    assert_eq!(r.overlay(), Overlay::default(), "Fullscreen");
    // Alive with no cards: nothing to draw, and no rect either, so a moving League publishes nothing.
    let mut calm = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut calm, &mut env, false, false);
    calm.tick(&mut env, t0);
    assert_eq!(calm.overlay(), Overlay::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_marks_go_with_the_first_look_without_cards_and_stay_through_an_unread_one() {
    let dir = logs_dir("overlay-marks-go");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    r.tick(&mut env, ms(t0, 200));
    assert_eq!(r.overlay().cards.len(), 3, "a look the band memo answers keeps them");
    // A hover over the titles: the cards are up but unread. The memo trusts a read for 10 s.
    // Two unread reads of the same band, 2 s apart: the second says so.
    ocr.0.borrow_mut().clear();
    r.tick(&mut env, ms(t0, 11_000));
    assert_eq!(r.overlay().cards.len(), 3, "an unread look keeps them");
    r.tick(&mut env, ms(t0, 13_000));
    assert!(this_game(&dir).contains("Cards up but unread"));
    assert_eq!(r.overlay().cards.len(), 3, "a second unread look keeps them too");
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    r.tick(&mut env, ms(t0, 13_200));
    assert!(r.game.tracker.cards_up(), "the pick waits out a flicker");
    assert!(r.overlay().cards.is_empty(), "the marks go with the cards");
    // The cards were only flickering: back at the next look.
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, ms(t0, 13_400));
    assert_eq!(r.overlay().cards.len(), 3);
    assert!(!this_game(&dir).contains("marks off"), "no click, so no marks-off line");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A capture of League at `CLIENT` with the cards' frames up and a title band of `v`: the pixel check
/// passes, and the band is never the plain capture's, so the band memo never answers a look at it.
fn band_at_client(v: u8) -> (Vec<u8>, u32, u32) {
    let (w, h) = CLIENT.pixel_size().unwrap();
    let (cards, cw, ch) = capture_of(&screen_sized(w, h, true));
    let out = retitled(&cards, cw, ch, v);
    assert!(bands_differ(&cards, &out, cw, ch), "band {v}");
    (out, cw, ch)
}

/// League at `CLIENT` with such a band and no names in it: OCR reads nothing (the shard cards that
/// follow a pick, the shop while dead, a set going as the next comes).
fn unreadable_at_client(env: &mut FakeEnv, ocr: &Script, v: u8) {
    ocr.0.borrow_mut().clear();
    env.screen = Some(band_at_client(v).0);
}

/// The line a screen unread after a click on card `n` gets.
fn marks_off(n: usize) -> String {
    format!("Cards unread after the click on card {n}: marks off until they read\n")
}

/// Level 7's cards as `Script` reads them: Sneakerhead, Blade Waltz and Symphony of War. Against
/// `three_cards()` two slots changed, so it's a new screen.
fn next_set() -> Vec<augur_core::matcher::Line> {
    vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5), line("Symphony of War", 0.74)]
}

#[test]
fn after_a_click_on_a_card_a_screen_it_can_t_read_has_no_marks() {
    // Lillia's 20:07 pick (the 2026-12-21 log): card 2 clicked in view, the cards go, the shard cards
    // come up in their frame (the pixel check passes, no augment names), one is clicked, they go. The
    // old grades stayed drawn over the shards.
    let dir = logs_dir("overlay-after-click");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    click_card(&mut env, CLIENT, 1);
    tick_until(&mut r, &mut env, t0, 0, 200);
    assert_eq!(r.overlay().cards.len(), 3, "the click's own look still reads them");
    env.screen = Some(screen_of(&env, false));
    tick_until(&mut r, &mut env, t0, 200, 600);
    assert!(r.overlay().cards.is_empty(), "two looks without them");
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 600, 1_400);
    let o = r.overlay();
    assert!(o.cards.is_empty() && o.pick.is_none() && o.under.is_empty(), "no marks over the shards: {o:?}");
    assert!(r.game.tracker.cards_up(), "the pick still waits for the close");
    click_card(&mut env, CLIENT, 2);
    tick_until(&mut r, &mut env, t0, 1_400, 1_800);
    assert!(r.overlay().cards.is_empty(), "a click on a shard brings nothing back");
    close_cards(&mut r, &mut env, t0, 1_800);
    let game = this_game(&dir);
    assert_eq!(game.matches(&marks_off(2)).count(), 1, "once a screen: {game}");
    assert!(game.contains("stays chosen\n"), "{game}");
    assert!(game.contains("Picked Sneakerhead\n"), "{game}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
    // Shards straight after the click, with no look without cards between: the marks go too.
    let dir = logs_dir("overlay-after-click-no-gap");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 200, 400);
    assert!(r.overlay().cards.is_empty(), "no gap");
    assert!(this_game(&dir).contains(&marks_off(1)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_a_pick_while_dead_the_shop_over_the_cards_has_no_marks() {
    // Dead after a pick (earlier games): card 1 clicked, the cards go, the shop opens over their frame.
    // What shows is what shows with no cards: the dead tracker, no card marks.
    let dir = logs_dir("overlay-dead-shop");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, true);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    env.screen = Some(screen_of(&env, false));
    tick_until(&mut r, &mut env, t0, 200, 600);
    let without = r.overlay();
    assert!(without.cards.is_empty());
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 600, 1_000);
    assert_eq!(r.overlay(), without, "over the shop: what's drawn with no cards");
    assert!(this_game(&dir).contains(&marks_off(1)), "the shop was looked at, unread");
    close_cards(&mut r, &mut env, t0, 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_set_right_after_a_pick_gets_its_own_marks() {
    // Thresh's 22:20:28 (the 2026-12-21 log): Sap Magic clicked, and the next look read the next set.
    let dir = logs_dir("overlay-second-set");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    // The next set: names of its own, and a band of its own (with the old band, the memo would answer).
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(band_at_client(0).0);
    tick_until(&mut r, &mut env, t0, 200, 400);
    assert_eq!(r.game.tracker.slots(), Some(vec![Some(2), Some(4), Some(3)]));
    assert_eq!(r.overlay().cards.len(), 3, "the next set's own marks at its first look");
    let game = this_game(&dir);
    assert!(game.contains("Picked Mystic Punch\n"), "{game}");
    assert!(!game.contains("marks off"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
    // The next set's first look unread (fading in): no marks on it, then its own with the read.
    let dir = logs_dir("overlay-second-set-fading");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 200, 400);
    assert!(r.overlay().cards.is_empty(), "no old marks over the set fading in");
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, 400, 600);
    assert_eq!(r.game.tracker.slots(), Some(vec![Some(2), Some(4), Some(3)]));
    assert_eq!(r.overlay().cards.len(), 3, "the new set's own marks");
    assert!(this_game(&dir).contains("Picked Mystic Punch\n"));
    // Its own click and unread look get their own line: the flag starts again with each screen.
    click_card(&mut env, CLIENT, 1);
    tick_until(&mut r, &mut env, t0, 600, 800);
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 800, 1_000);
    assert!(r.overlay().cards.is_empty());
    let game = this_game(&dir);
    assert_eq!(game.matches(&marks_off(1)).count(), 1, "{game}");
    assert_eq!(game.matches(&marks_off(2)).count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_sets_back_to_back_the_second_gets_its_marks_as_soon_as_it_reads() {
    // Two augment picks in a row: card 1 clicked, two looks as one set goes and the next comes
    // (unread, each band different), then the next set. No marks until it reads, then its own at
    // that very look. After a click, a band unlike the last unread one is read 400 ms after that read,
    // so the next set reads at 1000 ms, not 2 s on.
    let dir = logs_dir("overlay-back-to-back");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    let ((a, w, h), (b, _, _)) = (band_at_client(255), band_at_client(0));
    assert!(bands_differ(&a, &b, w, h), "the two transition looks' bands differ");
    for (at, v) in [(400, 255), (600, 0)] {
        unreadable_at_client(&mut env, &ocr, v);
        tick_until(&mut r, &mut env, t0, at - 200, at);
        assert!(r.overlay().cards.is_empty(), "{at} ms: no old marks");
    }
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(screen_of(&env, true));
    let mut at = 600;
    while r.game.tracker.slots() != Some(vec![Some(2), Some(4), Some(3)]) {
        assert!(r.overlay().cards.is_empty(), "{at} ms: no marks while the next set isn't read");
        assert!(at < 1_000, "read 400 ms after the last unread read (600 ms)");
        tick_until(&mut r, &mut env, t0, at, at + 200);
        at += 200;
    }
    assert_eq!(r.overlay().cards.len(), 3, "{at} ms: the next set's own marks at its read");
    assert!(this_game(&dir).contains("Picked Mystic Punch\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_the_next_set_before_it_reads_is_that_set_s_pick() {
    // Two augment sets back to back: card 1 clicked, two unread looks as one set goes and the next comes,
    // then card 2 of the next set clicked before a look reads it, and that set still up one look on. The click
    // was on the next set: the first keeps card 1, the next gets card 2.
    let dir = logs_dir("overlay-click-before-read");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    for (at, v) in [(400, 255), (600, 0)] {
        unreadable_at_client(&mut env, &ocr, v);
        tick_until(&mut r, &mut env, t0, at - 200, at);
    }
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(screen_of(&env, true));
    click_card(&mut env, CLIENT, 1);
    tick_until(&mut r, &mut env, t0, 600, 800);
    assert_eq!(
        r.game.tracker.slots(),
        Some(vec![Some(2), Some(4), Some(3)]),
        "the click's own look reads the next set"
    );
    // Still up at the next look.
    tick_until(&mut r, &mut env, t0, 800, 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)], "the first set keeps card 1");
    assert_eq!(
        r.overlay().cards.len(),
        3,
        "the next set's own marks: the moved choice doesn't take them off"
    );
    close_cards(&mut r, &mut env, t0, 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1), Pick::Known(4)], "card 2 of the next set");
    let game = this_game(&dir);
    let line = game.lines().find(|l| l.contains("Clicked card 2 at "));
    assert!(line.is_some_and(|l| l.ends_with(", made before they read")), "{game}");
    let (first, second) = (game.find("Picked Mystic Punch\n"), game.find("Picked Blade Waltz\n"));
    assert!(first.is_some() && second.is_some() && first < second, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_the_next_set_before_it_reads_is_its_pick_though_the_set_goes_at_the_next_look() {
    // As above, but the game takes the card at once: the look that follows the click is the last to show
    // the next set. That look reads it, so the click is still that set's pick.
    let dir = logs_dir("overlay-click-before-read-gone");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 200);
    for (at, v) in [(400, 255), (600, 0)] {
        unreadable_at_client(&mut env, &ocr, v);
        tick_until(&mut r, &mut env, t0, at - 200, at);
    }
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(screen_of(&env, true));
    click_card(&mut env, CLIENT, 1);
    tick_until(&mut r, &mut env, t0, 600, 800);
    close_cards(&mut r, &mut env, t0, 800);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1), Pick::Known(4)], "card 2 of the next set");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_the_next_set_shows_wasn_t_its_pick_goes_back_to_the_cards_before() {
    // Card 1 clicked and the game didn't take it (the cards read again), a hover over card 2's title and a
    // click on it, which the game took, then the next set at once. The click is counted on the next set until
    // a click on that set in view shows it wasn't its pick: the first set's pick is card 2, as today.
    let dir = logs_dir("overlay-click-moved-back");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 400);
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 400, 600);
    click_card(&mut env, CLIENT, 1);
    *ocr.0.borrow_mut() = next_set();
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, 600, 800);
    assert_eq!(r.game.tracker.slots(), Some(vec![Some(2), Some(4), Some(3)]), "the next set read at 800 ms");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    click_card(&mut env, CLIENT, 2);
    tick_until(&mut r, &mut env, t0, 800, 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)], "the first set's pick: Sneakerhead, as today");
    close_cards(&mut r, &mut env, t0, 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2), Pick::Known(3)]);
    let game = this_game(&dir);
    let line =
        "The click made before these cards read was on the cards before them: picked Sneakerhead there\n";
    assert!(game.contains(line), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The OCR reads over 6 s of unread looks at the cards' frame while dead, after a click on card 1 (or
/// none) and two looks without the cards: each look the next of `bands` (the title band's shade).
fn reads_over_unread_looks(name: &str, click: bool, bands: &[u8]) -> u32 {
    let dir = logs_dir(name);
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, true);
    r.tick(&mut env, t0);
    if click {
        click_card(&mut env, CLIENT, 0);
    }
    tick_until(&mut r, &mut env, t0, 0, 200);
    env.screen = Some(screen_of(&env, false));
    tick_until(&mut r, &mut env, t0, 200, 600);
    // Each band's screen built once: building one is most of the test's time.
    let screens: Vec<Vec<u8>> = bands.iter().map(|&v| band_at_client(v).0).collect();
    let before = r.game.reader.reads();
    let mut at = 600;
    for screen in screens.iter().cycle().take(30) {
        ocr.0.borrow_mut().clear();
        env.screen = Some(screen.clone());
        tick_until(&mut r, &mut env, t0, at, at + 200);
        at += 200;
    }
    assert!(r.game.tracker.cards_up(), "{name}: still up, unread");
    let _ = std::fs::remove_dir_all(&dir);
    r.game.reader.reads() - before
}

#[test]
fn after_a_click_a_screen_left_unread_costs_at_most_five_early_reads() {
    // The shop while dead after a pick, its scene moving behind (a band of its own each look): with no click
    // (a hover) the reads come as before, at 800, 1000, 3000 and 5000 ms; after one, five more at most:
    // 1400, 1800, 2200, 2600, 3000 (where the 2 s retry fell anyway), then 5000.
    // Lillia's shard cards (the 2026-12-21 log) as the tests draw them hold still: no early read.
    let moving = [255, 0, 128];
    assert_eq!(reads_over_unread_looks("unread-moving-no-click", false, &moving), 4);
    assert_eq!(reads_over_unread_looks("unread-still-no-click", false, &[255]), 3);
    assert_eq!(reads_over_unread_looks("unread-still-click", true, &[255]), 3);
    assert_eq!(reads_over_unread_looks("unread-moving-click", true, &moving), 8);
}

#[test]
fn after_a_click_the_game_didn_t_take_the_marks_come_back_when_the_cards_read_again() {
    // Thresh's 22:12:22 (the 2026-12-21 log): card 1 clicked and the cards stayed. Here a hover over the
    // titles follows: no marks for its unread look, back with the next read.
    let dir = logs_dir("overlay-click-not-taken");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_until(&mut r, &mut env, t0, 0, 400);
    assert_eq!(r.overlay().cards.len(), 3, "read after the click");
    unreadable_at_client(&mut env, &ocr, 255);
    tick_until(&mut r, &mut env, t0, 400, 600);
    assert!(r.overlay().cards.is_empty());
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(screen_of(&env, true));
    tick_until(&mut r, &mut env, t0, 600, 800);
    assert_eq!(r.overlay().cards.len(), 3, "the same cards read: their marks are back");
    assert!(r.game.tracker.picks().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Reads the names painted on a capture: each colour of its list is that name wherever it
/// shows, as one line around all of it. Real ink for the reader, unlike `FakeOcr`.
struct PixelOcr(Vec<([u8; 3], &'static str)>);

impl Ocr for PixelOcr {
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
        let lines = self.0.iter().filter_map(|(rgb, name)| {
            let (mut x0, mut y0, mut x1, mut y1, mut n) = (u32::MAX, u32::MAX, 0, 0, 0u32);
            for (i, px) in bgra.chunks_exact(4).enumerate() {
                if near(px[2], rgb[0]) && near(px[1], rgb[1]) && near(px[0], rgb[2]) {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                }
            }
            (n >= 20).then(|| augur_core::matcher::Line {
                text: name.to_string(),
                x: (x0 + x1) as f32 / 2.0 / w as f32,
                y: (y0 + y1) as f32 / 2.0 / h as f32,
                h: (y1 + 1 - y0) as f32 / h as f32,
            })
        });
        Some(lines.collect())
    }
    fn max_side(&self) -> u32 {
        2600
    }
}

const MP: [u8; 3] = [250, 0, 250];

const SH: [u8; 3] = [0, 250, 250];

const SW: [u8; 3] = [250, 250, 0];

const BW: [u8; 3] = [250, 0, 0];

/// The overlay's own notes, naming augments: other colours, the same names.
const NOTE_BW: [u8; 3] = [0, 0, 250];

const NOTE_MP: [u8; 3] = [0, 250, 0];

/// The capture of the 1920x1080 client: 1536x712, from (192, 129).
const CAPTURE_AT: (i32, i32) = (192, 129);

fn paint_at(bgra: &mut [u8], w: u32, r: Rect, rgb: [u8; 3]) {
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            bgra[i..i + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
    }
}

/// A title in a capture of the 1920x1080 client: a block mid-band at `x` (client pixels).
fn title_at(x: i32) -> Rect {
    let (top, rows) = augur_core::geometry::band_rows(712);
    Rect { x: x - CAPTURE_AT.0 - 20, y: (top + rows / 2) as i32 - 7, w: 40, h: 14 }
}

/// Card `slot`'s title, at its center.
fn title_block(layout: Layout, slot: usize) -> Rect {
    let f = card_frames(Rect { x: 0, y: 0, w: 1920, h: 1080 }, layout)[slot];
    title_at(f.x + f.w / 2)
}

/// A block inside card `slot`'s note, where the overlay writes it.
fn note_block(layout: Layout, slot: usize) -> Rect {
    let frame = card_frames(Rect { x: 0, y: 0, w: 1920, h: 1080 }, layout)[slot];
    let note = augur_ui::place::card(frame, augur_ui::place::Scale::new(1080, 1.0)).note;
    Rect { x: note.min.x as i32 + 10 - CAPTURE_AT.0, y: note.min.y as i32 + 10 - CAPTURE_AT.1, w: 40, h: 14 }
}

/// The capture of a 1920x1080 screen with cards at `offsets` (card pitches from the middle),
/// drawn as `screen_with_cards` draws its three.
fn cards_at(offsets: &[f32]) -> Vec<u8> {
    cards_drawn(offsets, true)
}

/// The same, with a light rim round each card's body or without one: then only the body
/// tells the pixel check the cards are up.
fn cards_drawn(offsets: &[f32], rim: bool) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(1920, 1080, |x, y| {
        let n = ((x * 7 + y * 13) % 40) as u8;
        let mut px = [60 + n, 100 + n, 90 + n, 255];
        for k in offsets {
            let dx = (x as f32 - (960.0 + k * 368.0)).abs();
            if dx <= 160.0 && (193.0..=718.0).contains(&(y as f32)) {
                px = if rim && dx >= 138.0 { [190, 190, 190, 255] } else { [1, 15, 16, 255] };
            }
        }
        image::Rgba(px)
    });
    capture_of(&img).0
}

/// A reroll's flip under the overlay's marks, with the overlay in captures (`in_captures`) or
/// kept out: the game's lines in augur.log, and the marks left after it.
fn notes_under_a_flip(in_captures: bool) -> (String, usize) {
    let dir = logs_dir(&format!("ink-notes-{in_captures}"));
    let ocr = PixelOcr(vec![
        (MP, "Mystic Punch"),
        (SH, "Sneakerhead"),
        (SW, "Symphony of War"),
        (NOTE_BW, "Blade Waltz"),
        (NOTE_MP, "Mystic Punch"),
    ]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(in_captures);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
    for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
        paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
    }
    env.screen = Some(cards);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    // Two cards mid-flip, their titles not readable, and the overlay's notes on screen.
    let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
    paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
    paint_at(&mut flip, 1536, note_block(Layout::Three, 0), NOTE_BW);
    paint_at(&mut flip, 1536, note_block(Layout::Three, 2), NOTE_MP);
    env.screen = Some(flip);
    r.tick(&mut env, ms(t0, 200));
    let (log, marks) = (this_game(&dir), r.overlay().cards.len());
    let _ = std::fs::remove_dir_all(&dir);
    (log, marks)
}

#[test]
fn a_note_naming_augments_never_reads_as_a_card_while_the_overlay_shows_in_captures() {
    let (log, marks) = notes_under_a_flip(true);
    assert!(log.contains("Cards: S Mystic Punch"), "{log}");
    assert!(!log.contains("Blade Waltz"), "the notes are blanked: {log}");
    assert_eq!(marks, 0, "one card read with the marks up: the cards are gone, and the marks go");
    // Kept out of captures, the reader is as before: this screen's notes would read.
    let (log, _) = notes_under_a_flip(false);
    assert!(log.contains("Blade Waltz"), "{log}");
}

#[test]
fn marks_drawn_while_kept_out_are_blanked_once_the_overlay_falls_into_captures() {
    // The marks go up and follow League to p1 while Windows keeps the overlay out of captures,
    // so nothing is blanked. Windows then drops the exclusion; League is back at p2 with a
    // flip, and the p1 marks still on screen: they're blanked at once, from the ink followed
    // while kept out.
    let dir = logs_dir("ink-kept-out-then-in");
    let ocr = PixelOcr(vec![
        (MP, "Mystic Punch"),
        (SH, "Sneakerhead"),
        (SW, "Symphony of War"),
        (NOTE_BW, "Blade Waltz"),
        (NOTE_MP, "Mystic Punch"),
    ]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(false);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let p2 = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    let p1 = Rect { y: 90, ..p2 };
    env.window = Some(Window { rect: p2, foreground: true });
    let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
    for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
        paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
    }
    env.screen = Some(cards);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    env.window = Some(Window { rect: p1, foreground: true });
    r.tick(&mut env, ms(t0, 100));
    assert_eq!(r.overlay().client, p1, "a pass without a look follows League");
    r.set_ink_in_captures(true);
    env.window = Some(Window { rect: p2, foreground: true });
    let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
    paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
    for (slot, rgb) in [(0, NOTE_BW), (2, NOTE_MP)] {
        let b = note_block(Layout::Three, slot);
        paint_at(&mut flip, 1536, Rect { y: b.y + 90, ..b }, rgb);
    }
    env.screen = Some(flip);
    r.tick(&mut env, ms(t0, 200));
    let game = this_game(&dir);
    assert!(!game.contains("Blade Waltz"), "the p1 notes are blanked: {game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn marks_published_between_two_looks_are_blanked_at_the_next_one() {
    // The marks go up with League at p2. A pass without a look follows League to p1, and the
    // window draws them there; League is back at p2 for the next look, with the p1 marks still
    // on screen.
    let dir = logs_dir("ink-between");
    let ocr = PixelOcr(vec![
        (MP, "Mystic Punch"),
        (SH, "Sneakerhead"),
        (SW, "Symphony of War"),
        (NOTE_BW, "Blade Waltz"),
        (NOTE_MP, "Mystic Punch"),
    ]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(true);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let p2 = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    let p1 = Rect { y: 90, ..p2 };
    env.window = Some(Window { rect: p2, foreground: true });
    let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
    for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
        paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
    }
    env.screen = Some(cards);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    env.window = Some(Window { rect: p1, foreground: true });
    r.tick(&mut env, ms(t0, 100));
    assert_eq!(r.overlay().client, p1, "a pass without a look follows League");
    env.window = Some(Window { rect: p2, foreground: true });
    // One title readable (a flip), and the notes the window still draws at p1.
    let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
    paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
    for (slot, rgb) in [(0, NOTE_BW), (2, NOTE_MP)] {
        let b = note_block(Layout::Three, slot);
        paint_at(&mut flip, 1536, Rect { y: b.y + 90, ..b }, rgb);
    }
    env.screen = Some(flip);
    r.tick(&mut env, ms(t0, 200));
    let game = this_game(&dir);
    assert!(!game.contains("Blade Waltz"), "the p1 notes are blanked: {game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_unread_look_with_the_marks_up_doesn_t_close_the_cards() {
    // The marks go with a look that reads fewer than two cards, but their ink stays blanked
    // for a second: meanwhile the pixel check would read blanked card bodies, so the band
    // decides, as while the marks were up.
    let dir = logs_dir("ink-unread");
    let ocr = PixelOcr(vec![(MP, "Mystic Punch"), (SH, "Sneakerhead"), (SW, "Symphony of War")]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(true);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let mut cards = cards_drawn(&[-1.0, 0.0, 1.0], false);
    for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
        paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
    }
    env.screen = Some(cards.clone());
    r.tick(&mut env, t0);
    let mut hovered = cards_drawn(&[-1.0, 0.0, 1.0], false);
    paint_at(&mut hovered, 1536, title_block(Layout::Three, 1), SH);
    env.screen = Some(hovered);
    r.tick(&mut env, ms(t0, 200));
    assert!(r.overlay().cards.is_empty(), "fewer than two read: the marks go");
    env.screen = Some(cards);
    r.tick(&mut env, ms(t0, 400));
    assert_eq!(r.overlay().cards.len(), 3, "read again at the next look");
    for at in (600..=3000).step_by(200) {
        r.tick(&mut env, ms(t0, at));
        assert!(r.game.tracker.cards_up(), "still up at {at} ms");
    }
    let game = this_game(&dir);
    assert!(!game.contains("Cards closed"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_panel_while_dead_is_blanked_over_the_maestro_left_card_until_the_cards_come() {
    let dir = logs_dir("ink-maestro");
    let ocr = PixelOcr(vec![
        (MP, "Mystic Punch"),
        (SH, "Sneakerhead"),
        (SW, "Symphony of War"),
        (BW, "Blade Waltz"),
    ]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(true);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    assert!(r.overlay().combo.as_ref().is_some_and(|c| c.expanded), "the tracker while dead");
    // A Maestro screen comes up while dead. Its left title sits where the tracker is drawn
    // (x 260 to 300; the tracker's shade reaches 293 at 70 %, 404 before), so it can't be read
    // through it.
    let mut four = cards_at(&[-1.5, -0.5, 0.5, 1.5]);
    paint_at(&mut four, 1536, title_at(280), MP);
    for (slot, rgb) in [(1, SH), (2, SW), (3, BW)] {
        paint_at(&mut four, 1536, title_block(Layout::Four, slot), rgb);
    }
    env.screen = Some(four);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(r.game.tracker.slots(), Some(vec![None, Some(2), Some(3), Some(4)]), "blanked with the panel");
    // The cards win, so the panel goes, and its ink isn't carried: the left title reads at the
    // next look.
    r.tick(&mut env, ms(t0, 700));
    assert_eq!(r.game.tracker.slots(), Some(vec![Some(1), Some(2), Some(3), Some(4)]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_overlay_shows_the_style_s_panel_while_dead_after_a_pick() {
    let dir = logs_dir("overlay-dead");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    env.clicks = vec![(600, 500)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert!(this_game(&dir).contains("Picked Mystic Punch"));
    env.build(3, true);
    r.tick(&mut env, ms(t0, at + 2000));
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.client), (0, CLIENT));
    let combo = o.combo.expect("the tracker while dead");
    assert_eq!((combo.title.as_str(), combo.expanded), ("Punch loop", true));
    assert_eq!(combo.items, vec![Item { id: 3118, name: "Malignance".into() }]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tracker_stays_expanded_for_fifteen_seconds_after_respawning() {
    let dir = logs_dir("overlay-respawn");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    assert!(r.overlay().combo.is_some_and(|c| c.expanded), "expanded while dead");
    // Respawned just after that answer: seen at the next dead poll, half a second later.
    env.build(3, false);
    r.tick(&mut env, ms(t0, 400));
    r.tick(&mut env, ms(t0, 500));
    assert!(r.expanded(), "respawned at 500 ms");
    // Alive: the Live Client every 2 s again.
    let asked = |env: &FakeEnv| env.asked.iter().filter(|a| *a == LIVE_DATA).count();
    let before = asked(&env);
    for at in (600..2500).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(asked(&env), before);
    r.tick(&mut env, ms(t0, 2500));
    assert_eq!(asked(&env), before + 1);
    r.tick(&mut env, ms(t0, 500 + 14_900));
    assert!(r.overlay().combo.is_some_and(|c| c.expanded), "still expanded at 14.9 s");
    r.tick(&mut env, ms(t0, 500 + 15_000));
    assert!(!r.expanded(), "15 s after the respawn");
    // No style is started here, so there is no goal to show compact: nothing at all.
    assert_eq!(r.overlay(), Overlay::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pass_after_the_fifteen_seconds_is_due_on_time() {
    let dir = logs_dir("overlay-respawn-due");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    env.build(3, false);
    r.tick(&mut env, ms(t0, 500));
    assert!(r.expanded());
    // A pass where nothing else is due before the end asks to be woken exactly at the end.
    let next = r.tick(&mut env, ms(t0, 500 + 14_600));
    assert_eq!(next, ms(t0, 500 + 15_000));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dying_again_ends_the_fifteen_seconds_and_a_respawn_starts_a_new_count() {
    let dir = logs_dir("overlay-respawn-reset");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    env.build(3, false);
    r.tick(&mut env, ms(t0, 500));
    assert!(r.expanded());
    // Dead again within the 15 s: expanded because dead; respawned again: a fresh 15 s.
    env.build(3, true);
    r.tick(&mut env, ms(t0, 2_600));
    assert!(r.expanded());
    env.build(3, false);
    r.tick(&mut env, ms(t0, 3_100));
    r.tick(&mut env, ms(t0, 3_100 + 14_000));
    assert!(r.expanded(), "the 15 s count from the last respawn");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_game_within_the_fifteen_seconds_starts_compact() {
    let dir = logs_dir("overlay-respawn-new-game");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    env.build(3, false);
    r.tick(&mut env, ms(t0, 500));
    assert!(r.expanded());
    // The game ends and another starts, all inside the 15 s.
    let mut at = 600;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        let until = at + 3_000;
        while at < until {
            r.tick(&mut env, ms(t0, at));
            at += 100;
        }
    }
    assert!(at < 500 + 15_000, "still inside the 15 s");
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
    assert!(!r.expanded(), "a new game starts compact");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_overlay_shows_the_core_build_while_dead_with_no_style_started() {
    let dir = logs_dir("overlay-core");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.tick(&mut env, t0);
    let o = r.overlay();
    let combo = o.combo.expect("the tracker while dead");
    assert_eq!((combo.title.as_str(), combo.track, o.cards.len()), ("Core build", None, 0));
    assert_eq!(combo.items, vec![Item { id: 3118, name: "Malignance".into() }]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_cards_win_over_the_panel_while_dead() {
    // On a client where the pick block can't clear the cards.
    let dir = logs_dir("overlay-dead-cards");
    let ocr = FakeOcr(Some(read_on(LINES_CLIENT, three_cards().0.unwrap())));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game_at(&mut r, &mut env, LINES_CLIENT, true, true);
    r.tick(&mut env, t0);
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.combo), (3, None));
    assert_eq!(o.pick, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn while_dead_the_cards_win_over_the_panel_beside_them_too() {
    // Where the block fits: no style started, so no tracker in it, and the core build's panel
    // stays away.
    let dir = logs_dir("overlay-dead-cards-block");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, true);
    r.tick(&mut env, t0);
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.combo), (3, None));
    let pick = o.pick.expect("the pick block");
    assert_eq!((pick.combo, pick.plan, pick.why), (None, None, None), "nothing on the left");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_card_slots_up_the_tracker_shows_only_in_the_pick_block_where_it_fits() {
    let dir = logs_dir("overlay-pick-tracker");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    for client in [CLIENT, LINES_CLIENT] {
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        in_mayhem_game(&mut env);
        env.build(3, false);
        let at = to_level7(&mut r, &mut env, &ocr, t0, client);
        let o = r.overlay();
        assert_eq!(o.combo, None, "{client:?}");
        if client == LINES_CLIENT {
            assert_eq!(o.pick, None);
            assert_eq!(
                o.under,
                ["Punch loop: Weave autos between spells.", "haste 85 / 135 · Q 2.2 s, W 7.6 s"]
            );
            continue;
        }
        // Beside the cards: Punch loop's tracker, compact, with its plan under it, and nothing above
        // the cards.
        assert!(o.under.is_empty(), "{o:?}");
        let pick = o.pick.expect("the pick block");
        assert_eq!(pick.plan.as_deref(), Some("Weave autos between spells."));
        assert_eq!(
            (pick.fresh, pick.cooldowns.as_slice()),
            (true, &["Q 2.2 s".to_string(), "W 7.6 s".into()][..])
        );
        let c = pick.combo.expect("the tracker in the block");
        assert_eq!((c.title.as_str(), c.expanded), ("Punch loop", false));
        // Dead at the pick: still compact, and still only in the block.
        env.build(7, true);
        tick_until(&mut r, &mut env, t0, at, at + 2_500);
        assert!(r.expanded() && r.game.tracker.cards_up());
        let o = r.overlay();
        assert_eq!(o.combo, None);
        assert_eq!(
            o.pick.and_then(|p| p.combo).map(|c| (c.title, c.expanded)),
            Some(("Punch loop".into(), false))
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_loop_the_list_has_no_target_for_shows_the_fallback_and_its_tip_with_the_cards() {
    use augur_core::combo::Track;
    let dir = logs_dir("overlay-loop-fallback");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    for client in [CLIENT, LINES_CLIENT] {
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, archmage_pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(no_target_styles(), "built in", &[]);
        let core = r.styles.as_ref().map(|s| s.styles[0].core.clone());
        assert_eq!(core, Some(vec![1, 2087]), "the pack knows Archmage, so the core keeps it");
        in_mayhem_game(&mut env);
        env.build(3, false);
        to_level7(&mut r, &mut env, &ocr, t0, client);
        let o = r.overlay();
        // Sneakerhead's haste counts against the fallback, as against a champion's own target.
        assert_eq!(o.cards[0].note.as_deref(), Some("+60 haste → 145 / 220"), "{client:?}");
        if client == LINES_CLIENT {
            let lines =
                ["Punch loop: Weave autos between spells.", "Two spells, close cooldowns · haste 85 / 220"];
            assert_eq!((o.pick, o.under), (None, lines.map(String::from).to_vec()));
            continue;
        }
        let pick = o.pick.expect("the pick block");
        assert!(pick.cooldowns.is_empty(), "no row names the spells: {:?}", pick.cooldowns);
        let c = pick.combo.expect("the tracker in the block");
        assert_eq!(c.condition.as_deref(), Some(augur_core::goals::LOOP_TIP));
        let Some(Track::Stat { now, target, .. }) = &c.track else { panic!("{:?}", c.track) };
        assert_eq!((now.as_str(), target.as_str()), ("85", "220"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pick_mode_is_pick_fits_on_the_overlay_s_client_and_look() {
    use augur_ui::place::{Scale, pick_fits};
    // The decision as the painter's look gives it, at the client the overlay covers, with the
    // layout's cards.
    let decided = |r: &Runner, layout: Layout| {
        let o = r.overlay();
        assert!(!o.cards.is_empty(), "{o:?}");
        assert_eq!(o.pick.as_ref().map(|p| p.at), r.pick_mode(), "the overlay's block is the decision's");
        pick_fits(o.client, layout, &o.look, Scale::new(o.client.h, 1.0))
    };
    let dir = logs_dir("pick-mode");
    // Three cards at today's look: the block fits at 16:9 and 21:9, not at 4:3. The player's
    // options decide it too, switched on the same runner, so the look is resolved again for each:
    // with a 145 % tracker the block's column reaches the first card at 16:9; with the tracker moved
    // to (0.3, 0.1), over the first card on all three screens, the look keeps it clear, hard against
    // that card's left at 16:9 and 21:9, where the block's gap reaches the card, and below the cards
    // at 4:3, which has no room on the left, where the block fits. Each differs from today's answer
    // on at least one screen, so a decision on today's look fails.
    let big = Choice { tracker_size: 145, ..Choice::default() };
    let moved = Choice { tracker_at: Some([0.3, 0.1]), ..Choice::default() };
    for (client, fits) in [
        (CLIENT, [true, false, false]),
        (LINES_CLIENT, [false, false, true]),
        (Rect { w: 2560, ..CLIENT }, [true, true, false]),
    ] {
        let ocr = FakeOcr(Some(read_on(client, three_cards().0.unwrap())));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game_at(&mut r, &mut env, client, true, false);
        r.tick(&mut env, t0);
        assert_eq!(r.game.tracker.slots().map(|s| s.len()), Some(3));
        for (choice, fits) in [Choice::default(), big, moved].into_iter().zip(fits) {
            r.set_choice(choice);
            let at = decided(&r, Layout::Three);
            assert_eq!(r.pick_mode(), at, "{choice:?} {client:?}");
            assert_eq!(at.is_some(), fits, "{choice:?} {client:?}");
        }
    }
    // Four cards at 16:9: the left one sits in the tracker's column, so the lines show; three
    // would have fit.
    let ocr = PixelOcr(vec![
        (MP, "Mystic Punch"),
        (SH, "Sneakerhead"),
        (SW, "Symphony of War"),
        (BW, "Blade Waltz"),
    ]);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let mut four = cards_at(&[-1.5, -0.5, 0.5, 1.5]);
    for (slot, rgb) in [MP, SH, SW, BW].into_iter().enumerate() {
        paint_at(&mut four, 1536, title_block(Layout::Four, slot), rgb);
    }
    env.screen = Some(four);
    r.tick(&mut env, t0);
    assert_eq!(r.game.tracker.slots().map(|s| s.len()), Some(4));
    assert_eq!((r.pick_mode(), decided(&r, Layout::Four)), (None, None));
    assert!(decided(&r, Layout::Three).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pick_s_decision_needs_an_answer_from_the_game_this_game_a_game_window_and_slots() {
    let dir = logs_dir("pick-mode-none");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    to_level7(&mut r, &mut env, &ocr, t0, CLIENT);
    assert!(r.pick_mode().is_some());
    // No answer from the game this game: nothing can draw the tracker, so the lines above the
    // cards say the plan, as before the block.
    let build = r.game.build.take();
    assert_eq!(r.pick_mode(), None);
    let o = r.overlay();
    assert_eq!((o.pick, o.under), (None, vec!["Punch loop: Weave autos between spells.".to_string()]));
    r.game.build = build;
    // No game window known, or no card slots: no decision.
    let window = r.game_window.take();
    assert_eq!(r.pick_mode(), None);
    r.game_window = window;
    assert!(r.pick_mode().is_some());
    r.game.tracker = Tracker::default();
    assert_eq!(r.pick_mode(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_equal_ticks_publish_the_overlay_once() {
    let dir = logs_dir("overlay-once");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    // The window starts with nothing to show.
    let mut shown = Some(Overlay::default());
    let published = std::cell::RefCell::new(Vec::new());
    let mut publish = |o: &Overlay| published.borrow_mut().push(o.clone());
    for at in [0, 200, 400] {
        r.tick(&mut env, ms(t0, at));
        publish_changed(&mut shown, r.overlay(), &mut publish);
    }
    assert_eq!(published.borrow().len(), 1);
    assert_eq!(published.borrow()[0].cards.len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_loop_wakes_every_tenth_of_a_second_while_the_overlay_shows_something() {
    let now = Instant::now();
    let later = ms(now, 2000);
    assert_eq!(sleep_for(later, now, false), Duration::from_secs(2), "nothing drawn: when due");
    assert_eq!(sleep_for(later, now, true), OVERLAY_TICK);
    assert_eq!(OVERLAY_TICK, Duration::from_millis(100));
    assert_eq!(sleep_for(ms(now, 80), now, true), Duration::from_millis(80), "due sooner");
    for drawn in [false, true] {
        assert_eq!(sleep_for(now, now, drawn), LOOP_REST, "a pass that's due at once still rests");
    }
}

#[test]
fn only_the_long_waits_park_so_a_games_short_ones_keep_their_timing() {
    for short in [LOOP_REST, Duration::from_millis(80), OVERLAY_TICK] {
        assert!(!parks(short), "{short:?} sleeps");
    }
    for long in [OVERLAY_TICK + Duration::from_millis(1), DEAD_POLL_EVERY, POLL_EVERY, CLIENT_EVERY] {
        assert!(parks(long), "{long:?} parks");
    }
}

#[test]
fn the_overlay_follows_league_s_window_at_every_tick_while_it_shows_something() {
    let dir = logs_dir("overlay-follows");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    let next = r.tick(&mut env, t0);
    assert!(r.overlay().combo.is_some());
    assert!(next > ms(t0, 200), "no look and no poll due for the next two ticks");
    env.window = Some(Window { rect: CLIENT, foreground: false });
    r.tick(&mut env, ms(t0, 100));
    assert_eq!(r.overlay(), Overlay::default(), "alt-tab");
    let moved = Rect { x: 300, y: 0, ..CLIENT };
    env.window = Some(Window { rect: moved, foreground: true });
    r.tick(&mut env, ms(t0, 200));
    assert_eq!(r.overlay().client, moved);
    assert!(r.overlay().combo.is_some());
    assert_eq!(env.asked.iter().filter(|a| *a == "capture").count(), 1, "one look, at the start");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_end_clears_the_overlay() {
    let dir = logs_dir("overlay-game-end");
    let ocr = three_cards();
    for (cards, dead) in [(true, false), (false, true)] {
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, cards, dead);
        let mut shown = Some(Overlay::default());
        let published = std::cell::RefCell::new(Vec::new());
        let mut publish = |o: &Overlay| published.borrow_mut().push(o.clone());
        r.tick(&mut env, t0);
        publish_changed(&mut shown, r.overlay(), &mut publish);
        // League's window stays open on the end-of-game screen.
        env.session("EndOfGame", 2400, 77);
        r.tick(&mut env, ms(t0, 2000));
        publish_changed(&mut shown, r.overlay(), &mut publish);
        let published = published.into_inner();
        assert_eq!(published.len(), 2, "cards {cards}, dead {dead}");
        assert_eq!((published[0].cards.len(), published[0].combo.is_some()), (3 * cards as usize, dead));
        assert_eq!(published[1], Overlay::default(), "cards {cards}, dead {dead}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Timing, with a check: the game loop's `overlay()` while the cards are up, a style started and
/// its goal running, at 1080p. The median of 1,000 calls is printed and held to 50 µs. Run in
/// release: `cargo test --release -p augur the_overlay_with_cards_up_takes_at_most_50_us -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn the_overlay_with_cards_up_takes_at_most_50_us() {
    let dir = logs_dir("overlay-timing");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    // Mystic Punch picked: Punch loop starts, with its goal.
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    // Level 7's cards, with the loop's plan and goal beside them.
    *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
    env.build(7, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let level7 = 2000.max(at + 200);
    tick_until(&mut r, &mut env, t0, level7, level7 + 1_000);
    let o = r.overlay();
    assert!(r.game.tracker.cards_up() && o.cards.len() == 2, "{o:?}");
    assert!(o.pick.is_some(), "the pick block's path is timed: {o:?}");
    let mut took: Vec<Duration> = (0..1_000)
        .map(|_| {
            let started = std::time::Instant::now();
            std::hint::black_box(r.overlay());
            started.elapsed()
        })
        .collect();
    took.sort();
    let median = took[took.len() / 2];
    println!("overlay() with the cards up: median {:.1} µs of 1,000 calls", median.as_secs_f64() * 1e6);
    assert!(median <= Duration::from_micros(50), "{median:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `PixelOcr` that counts its passes.
struct Counted {
    ocr: PixelOcr,
    passes: std::cell::Cell<usize>,
}

impl Ocr for Counted {
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        self.passes.set(self.passes.get() + 1);
        self.ocr.recognize(bgra, w, h)
    }
    fn max_side(&self) -> u32 {
        self.ocr.max_side()
    }
}

/// Three cards of 1080p League at `CLIENT`, each with its title (a colour of `PixelOcr`'s) painted
/// where it's given.
fn titled(titles: [Option<[u8; 3]>; 3]) -> Vec<u8> {
    let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
    for (slot, rgb) in titles.into_iter().enumerate() {
        if let Some(rgb) = rgb {
            paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
        }
    }
    cards
}

/// A game with its overlay in captures: Mystic Punch picked off a first screen of two read cards
/// (Punch loop starts), then a second screen of three cards, all read, at level 7, looked at every
/// 200 ms for four seconds. With `answered` the game answers with your build, so the plan goes in
/// the block beside the cards; without (the build forgotten), in the lines above them. The OCR
/// passes the second screen took, the game's lines in augur.log and the overlay at its end.
fn a_second_screen(answered: bool) -> (usize, String, Overlay) {
    let dir = logs_dir(&format!("ink-block-{answered}"));
    let ocr = Counted {
        ocr: PixelOcr(vec![
            (MP, "Mystic Punch"),
            (SH, "Sneakerhead"),
            (SW, "Symphony of War"),
            (BW, "Blade Waltz"),
        ]),
        passes: std::cell::Cell::new(0),
    };
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(true);
    let mut env = FakeEnv::default();
    r.swap_styles(styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(titled([Some(MP), Some(SH), None]));
    tick_at(&mut r, &mut env, t0);
    click_card(&mut env, CLIENT, 0);
    tick_at(&mut r, &mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    assert_eq!(r.game.tracker.known(), [1], "Mystic Punch picked");
    // An idle look a second and more on: nothing of the first screen is carried, so the second
    // screen's block is a mask appearing for the first time.
    let idle = at + 1_200;
    tick_at(&mut r, &mut env, ms(t0, idle));
    let carried = r.ink.at(&r.overlay(), ms(t0, idle));
    // Only the fight's tracker is inked: the block's mask, which the second screen will bring, isn't.
    let block = augur_ui::place::pick_fits(
        Rect { x: 0, y: 0, ..CLIENT },
        Layout::Three,
        &Look::default(),
        augur_ui::place::Scale::new(CLIENT.h, 1.0),
    )
    .expect("the block fits");
    let mask = Rect { x: CLIENT.x + block.mask.x, y: CLIENT.y + block.mask.y, ..block.mask };
    assert!(!carried.contains(&mask), "the block's mask isn't carried into the second screen: {carried:?}");
    env.build(7, false);
    env.screen = Some(titled([Some(BW), Some(MP), Some(SW)]));
    if !answered {
        // No answer from the game for the rest of the game (the Live Client's port closed): the
        // build isn't known, nothing can draw the tracker, and the plan goes above the cards.
        env.live = None;
        r.game.build = None;
    }
    let before = ocr.passes.get();
    for ms_on in (idle + 200..idle + 4_000).step_by(200) {
        tick_at(&mut r, &mut env, ms(t0, ms_on));
    }
    let (log, o) = (this_game(&dir), r.overlay());
    let _ = std::fs::remove_dir_all(&dir);
    (ocr.passes.get() - before, log, o)
}

#[test]
fn a_three_card_pick_with_the_block_and_its_ink_in_captures_reads_all_three_titles_in_one_more_pass_at_most()
{
    let (lines_passes, log, lines) = a_second_screen(false);
    assert_eq!(
        (lines.pick.is_none(), lines.under.is_empty()),
        (true, false),
        "the plan above the cards: {lines:?} {log}"
    );
    assert!(log.contains("Cards: A Blade Waltz | S Mystic Punch | few games Symphony of War"), "{log}");
    let (block_passes, log, block) = a_second_screen(true);
    let pick = block.pick.expect("the block beside the cards");
    assert!(block.under.is_empty());
    assert_eq!(block.cards.len(), 3, "all three read with the block's mask blanked: {log}");
    assert!(log.contains("Cards: A Blade Waltz | S Mystic Punch | few games Symphony of War"), "{log}");
    assert!(pick.plan.is_some(), "{pick:?}");
    eprintln!(
        "OCR passes on the second screen: {lines_passes} with the lines, {block_passes} with the block"
    );
    assert!(block_passes <= lines_passes + 1, "{block_passes} passes with the block, {lines_passes} without");
}

#[test]
fn a_maestro_screen_read_as_three_for_one_look_recovers_from_its_three_visible_titles_under_the_block_s_mask()
{
    let dir = logs_dir("ink-block-maestro");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.set_ink_in_captures(true);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    env.screen = Some(cards_at(&[-1.5, -0.5, 0.5, 1.5]));
    // One look reads the Maestro screen as three: the block goes up beside them.
    tick_at(&mut r, &mut env, t0);
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.pick.is_some()), (3, true), "read as three: the block");
    let mask = o.pick.unwrap().at.mask;
    // The risky case: that mask is over the Maestro screen's left card, whose title it blanks.
    let left = card_frames(Rect { x: 0, y: 0, ..CLIENT }, Layout::Four)[0];
    let overlap = mask.x < left.x + left.w
        && left.x < mask.x + mask.w
        && mask.y < left.y + left.h
        && left.y < mask.y + mask.h;
    assert!(overlap, "{mask:?} is not over the left Maestro card {left:?}");
    // While the mask is carried only the three right titles can be read, at the four's places; once
    // it's dropped, all four.
    let (names, xs) =
        (["Mystic Punch", "Sneakerhead", "Symphony of War", "Blade Waltz"], [0.141, 0.38, 0.62, 0.859]);
    let titles = |from: usize| names.iter().zip(xs).skip(from).map(|(n, x)| line(n, x)).collect::<Vec<_>>();
    let screen = Rect { x: CLIENT.x + mask.x, y: CLIENT.y + mask.y, ..mask };
    let mut timeline = Vec::new();
    for at in (200..=2_600).step_by(200) {
        let now = ms(t0, at);
        // The titles the capture still shows at this look: blanked while the last look's ink holds the mask.
        let held = r.ink.at(&r.overlay(), now).contains(&screen);
        *ocr.0.borrow_mut() = titles(usize::from(held));
        tick_at(&mut r, &mut env, now);
        let o = r.overlay();
        let carried = r.ink.at(&o, now).contains(&screen);
        timeline.push((
            at,
            o.cards.len(),
            o.pick.is_some(),
            carried,
            r.game.tracker.slots().map(|s| s.len()),
        ));
    }
    let _ = std::fs::remove_dir_all(&dir);
    // Four from the first look after, from the three titles, with no block beside them.
    assert_eq!(timeline[0].4, Some(4), "{timeline:?}");
    assert!(timeline.iter().all(|t| !t.2), "no block beside four cards: {timeline:?}");
    // The mask is carried exactly `CARRY` from that look, then dropped, and the fourth title reads.
    let drop = timeline[0].0;
    let carry = crate::ink::CARRY.as_millis() as u64;
    for t in &timeline {
        assert_eq!(t.3, t.0 < drop + carry, "carried at {} ms: {timeline:?}", t.0);
    }
    assert_eq!(timeline[0].1, 3, "three of the four read under the mask: {timeline:?}");
    assert_eq!(timeline.last().unwrap().1, 4, "the fourth title read after the carry: {timeline:?}");
}

/// `the_overlay_with_cards_up_takes_at_most_50_us` on a loop the list has no target for: the
/// fallback's path, held to the same 50 µs. Run in release: `cargo test --release -p augur
/// the_overlay_with_cards_up_and_a_fallback_goal_takes_at_most_50_us -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_overlay_with_cards_up_and_a_fallback_goal_takes_at_most_50_us() {
    let dir = logs_dir("overlay-timing-fallback");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, archmage_pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.swap_styles(no_target_styles(), "built in", &[]);
    r.tick(&mut env, t0);
    // Mystic Punch picked: Punch loop starts, with the fallback's goal.
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
    env.build(7, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let level7 = 2000.max(at + 200);
    tick_until(&mut r, &mut env, t0, level7, level7 + 1_000);
    let o = r.overlay();
    assert!(r.game.tracker.cards_up() && o.cards.len() == 2, "{o:?}");
    let tip = o.pick.as_ref().and_then(|p| p.combo.as_ref()).and_then(|c| c.condition.as_deref());
    assert_eq!(tip, Some(augur_core::goals::LOOP_TIP), "the fallback's path is timed: {o:?}");
    let mut took: Vec<Duration> = (0..1_000)
        .map(|_| {
            let started = std::time::Instant::now();
            std::hint::black_box(r.overlay());
            started.elapsed()
        })
        .collect();
    took.sort();
    let median = took[took.len() / 2];
    println!("overlay() with a fallback goal: median {:.1} µs of 1,000 calls", median.as_secs_f64() * 1e6);
    assert!(median <= Duration::from_micros(50), "{median:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_overlay_is_drawn_with_the_player_s_options_and_today_s_without_any() {
    let dir = logs_dir("overlay-look");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().cards.len(), 3);
    assert_eq!(r.overlay().look, Look::default(), "no options set: today's");
    let chosen = Choice {
        tracker_size: 120,
        tracker_at: Some([0.836, 0.22]),
        card_size: 80,
        card_look: CardLook::Clean,
    };
    r.set_choice(chosen);
    r.tick(&mut env, ms(t0, 200));
    let look = r.overlay().look;
    assert_eq!((look.cards, look.card_look), (80, CardLook::Clean));
    assert_eq!(
        look,
        augur_ui::place::look_for(CLIENT.w, CLIENT.h, &chosen),
        "resolved for League's client area"
    );
    // Nothing to draw is the empty overlay, whatever the options.
    env.window = Some(Window { rect: CLIENT, foreground: false });
    r.tick(&mut env, ms(t0, 400));
    assert_eq!(r.overlay(), Overlay::default());
    let _ = std::fs::remove_dir_all(&dir);
}

thread_local! {
    /// How many looks `counted` resolved on this test's thread.
    static RESOLVED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// `place::look_for`, counted.
fn counted(w: i32, h: i32, choice: &Choice) -> Look {
    RESOLVED.with(|n| n.set(n.get() + 1));
    augur_ui::place::look_for(w, h, choice)
}

#[test]
fn the_look_is_resolved_once_per_change_of_screen_or_options_not_once_a_pass() {
    let dir = logs_dir("overlay-look-once");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_look_for(counted);
    // No captures: a thousand passes stay quick.
    r.reading_off();
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    let resolved = || RESOLVED.with(|n| n.get());
    let before = resolved();
    let mut at = 0;
    let mut passes = |r: &mut Runner, env: &mut FakeEnv, n: usize| {
        for _ in 0..n {
            r.tick(env, ms(t0, at));
            // As the loop publishes after each pass.
            assert!(r.overlay().combo.is_some(), "the tracker while dead, at {at} ms");
            at += 100;
        }
    };
    passes(&mut r, &mut env, 1_000);
    assert_eq!(resolved() - before, 1, "one screen and one choice: once in 1,000 passes");
    r.set_choice(Choice { card_size: 80, ..Choice::default() });
    passes(&mut r, &mut env, 10);
    assert_eq!(resolved() - before, 2, "a change of options");
    env.window = Some(Window { rect: Rect { x: 0, y: 0, ..CLIENT }, foreground: true });
    passes(&mut r, &mut env, 10);
    assert_eq!(resolved() - before, 2, "League moved, not resized: the same screen");
    env.window = Some(Window { rect: Rect { w: 2560, h: 1440, ..CLIENT }, foreground: true });
    passes(&mut r, &mut env, 10);
    assert_eq!(resolved() - before, 3, "another size");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tracker_too_big_for_this_screen_is_drawn_at_a_size_that_fits_and_said_once_a_run() {
    let dir = logs_dir("overlay-look-fits");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.reading_off();
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    // 16:10, where the tracker has a clear spot beside the cards up to 110 %.
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1200 }, foreground: true });
    r.set_choice(Choice { tracker_size: 130, ..Choice::default() });
    r.tick(&mut env, t0);
    assert_eq!(r.overlay().look.tracker, 110);
    let first = read_log(&dir, "augur.log");
    assert!(
        first.contains("Tracker: 130 % doesn't fit beside the cards on this screen; drawn at 110 %"),
        "{first}"
    );
    for at in (100..3_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    r.set_choice(Choice { tracker_size: 145, ..Choice::default() });
    for at in (3_000..4_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(r.overlay().look.tracker, 110, "the chosen size stays; only the drawing fits");
    // 4:3, another screen that clamps: still the one line.
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1440, h: 1080 }, foreground: true });
    for at in (4_000..5_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(r.overlay().look.tracker, 110);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("doesn't fit beside the cards").count(), 1, "{log}");
    assert!(
        log.contains("Tracker: 130 % doesn't fit beside the cards on this screen; drawn at 110 %"),
        "{log}"
    );
    // At 16:9 every size up to the cap fits: nothing to say.
    let wide_dir = logs_dir("overlay-look-fits-wide");
    let mut wide = Runner::new(&ocr, pack(), &wide_dir, t0);
    wide.reading_off();
    let mut env = FakeEnv::default();
    overlay_game(&mut wide, &mut env, false, true);
    wide.set_choice(Choice { tracker_size: 145, ..Choice::default() });
    wide.tick(&mut env, t0);
    assert_eq!(wide.overlay().look.tracker, 145);
    assert!(!read_log(&wide_dir, "augur.log").contains("doesn't fit"));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&wide_dir);
}

#[test]
fn a_change_of_options_is_an_overlay_change_and_publishes_once() {
    let dir = logs_dir("overlay-look-publish");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, true, false);
    let mut shown = Some(Overlay::default());
    let published = std::cell::RefCell::new(Vec::new());
    let mut publish = |o: &Overlay| published.borrow_mut().push(o.clone());
    for at in [0, 200] {
        r.tick(&mut env, ms(t0, at));
        publish_changed(&mut shown, r.overlay(), &mut publish);
    }
    r.set_choice(Choice { card_size: 80, ..Choice::default() });
    for at in [400, 600] {
        r.tick(&mut env, ms(t0, at));
        publish_changed(&mut shown, r.overlay(), &mut publish);
    }
    let published = published.into_inner();
    assert_eq!(published.len(), 2, "the marks, then the marks at 80 %");
    assert_eq!((published[0].look.cards, published[1].look.cards), (100, 80));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_fit_line_waits_for_the_tracker_to_be_drawn() {
    let dir = logs_dir("overlay-look-fits-drawn");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.reading_off();
    let mut env = FakeEnv::default();
    // Alive with no cards: no tracker yet.
    overlay_game(&mut r, &mut env, false, false);
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1200 }, foreground: true });
    r.set_choice(Choice { tracker_size: 130, ..Choice::default() });
    for at in (0..1_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert!(r.overlay().combo.is_none(), "nothing drawn");
    assert!(!read_log(&dir, "augur.log").contains("doesn't fit"), "said before a tracker was drawn");
    // Dead: the tracker shows, at the size that fits.
    env.build(3, true);
    for at in (1_000..4_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert!(r.overlay().combo.is_some(), "the tracker while dead");
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("doesn't fit beside the cards").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_window_with_no_area_resolves_no_look_and_says_nothing() {
    let dir = logs_dir("overlay-look-no-area");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_look_for(counted);
    r.reading_off();
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.set_choice(Choice { tracker_size: 130, ..Choice::default() });
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 0, h: 0 }, foreground: true });
    let before = RESOLVED.with(|n| n.get());
    for at in (0..1_000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(RESOLVED.with(|n| n.get()) - before, 0, "no look for a window with no area");
    assert!(!read_log(&dir, "augur.log").contains("doesn't fit"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_s_labels_keep_today_s_look_whatever_the_options() {
    let dir = logs_dir("overlay-look-bench");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, bench_pack(), &dir, t0)
        .with_spells(spells_of)
        .with_bench_gate(true)
        .with_look_for(counted);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_576), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    env.benched(99, &[10, 238, 1]);
    r.set_choice(Choice { tracker_size: 130, tracker_at: None, card_size: 65, card_look: CardLook::Minimal });
    let before = RESOLVED.with(|n| n.get());
    for at in [0, 500, 1_000] {
        r.tick(&mut env, ms(t0, at));
    }
    let o = r.overlay();
    assert_eq!(o.bench.len(), 2, "the labels show");
    assert_eq!(o.look, Look::default(), "the bench's win rates aren't card notes");
    assert_eq!(RESOLVED.with(|n| n.get()) - before, 0, "no look resolved for the League client");
    assert!(!read_log(&dir, "augur.log").contains("doesn't fit"));
    let _ = std::fs::remove_dir_all(&dir);
}
