use super::*;

#[test]
fn the_game_s_end_logs_the_reader_s_looks_by_its_pace() {
    let dir = logs_dir("reader-waits");
    // Nothing to read: no cards come up.
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // The loading screen: the game has started, but no level yet (no Live Client answer) for 4 s.
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    // Level 3 with no cards on screen: a pick owed, alive, for 10 s.
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 4_000, 14_000);
    // Dead for 30 s, then alive again for 20 s; then the game ends.
    env.build(3, true);
    tick_until(&mut r, &mut env, t0, 14_000, 44_000);
    env.build(3, false);
    tick_until(&mut r, &mut env, t0, 44_000, 64_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 64_000, 66_000);
    let game = this_game(&dir);
    let lines: Vec<&str> = game.lines().filter_map(|l| l.find("Card reader").map(|at| &l[at..])).collect();
    assert_eq!(lines.len(), 3, "{game}");
    assert!(lines[0].starts_with("Card reader: "), "{}", lines[0]);
    assert!(lines[0].contains(" ms on average), the slowest "), "{}", lines[0]);
    // Dead counts from the first answer that says so (they come every 2 s alive) to the first
    // that doesn't (every half second dead). Nothing counts until the level comes, with the Live
    // Client's answer at 6 s: the loading screen's 4 s, then the wait for that answer.
    assert_eq!(
        lines[1],
        "Card reader in 1.0 min of game: a pick owed alive 63 looks in 0.5 min (120 a minute); dead \
         57 in 0.5 min (120 a minute); fast window 0 in 0.0 min; nothing owed 0 in 0.0 min; after the \
         4th pick 0 in 0.0 min; cards up 0 in 0.0 min",
        "{game}"
    );
    assert!(
        lines[2].starts_with("Card reader time: capture ") && lines[2].ends_with(" ms on average"),
        "{}",
        lines[2]
    );
    // The next game's lines hold only its own time: 8 s owed alive, from its start.
    let mut at = 66_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    tick_until(&mut r, &mut env, t0, at, at + 6_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, at + 6_000, at + 8_000);
    let game = this_game(&dir);
    assert!(
        game.contains(
            "Card reader in 0.1 min of game: a pick owed alive 16 looks in 0.1 min (120 a minute); \
             dead 0 in 0.0 min; fast window 0 in 0.0 min; nothing owed 0 in 0.0 min; after the 4th \
             pick 0 in 0.0 min; cards up 0 in 0.0 min"
        ),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tick as `tick_until` does; the times of the passes that captured the screen: the looks.
fn looks_until(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, until: u64) -> Vec<u64> {
    let captures = |env: &FakeEnv| env.asked.iter().filter(|a| *a == "capture").count();
    let (mut at, mut looks) = (from, Vec::new());
    loop {
        let before = captures(env);
        let next = r.tick(env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        if captures(env) > before {
            looks.push(at);
        }
        if at >= until {
            return looks;
        }
        at = next.clamp(at + 1, until);
    }
}

/// The gaps between `looks`, in ms.
fn gaps(looks: &[u64]) -> Vec<u64> {
    looks.windows(2).map(|w| w[1] - w[0]).collect()
}

/// When the next Live Client read is due, in ms after `t0`.
fn next_live(r: &Runner, t0: Instant) -> u64 {
    r.next_live.saturating_duration_since(t0).as_millis() as u64
}

#[test]
fn after_a_pick_the_reader_looks_each_half_second_for_5_s_then_at_the_heartbeat() {
    for clicked in [true, false] {
        let dir = logs_dir(if clicked { "pace-picked" } else { "pace-picked-unknown" });
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        // The only pick owed so far, known or not: the window opens all the same.
        let picked = if clicked {
            pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[])
        } else {
            // Two names read, and a click on the card whose name never was: an unknown pick.
            *ocr.0.borrow_mut() = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
            in_mayhem_game(&mut env);
            env.build(3, false);
            env.window = Some(Window { rect: CLIENT, foreground: true });
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
            r.tick(&mut env, t0);
            env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
            r.tick(&mut env, ms(t0, 200));
            let at = close_cards(&mut r, &mut env, t0, 200);
            ocr.0.borrow_mut().clear();
            assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
            let unknown = "Cards closed after a click on card 3, whose name was never read: unknown pick";
            assert!(this_game(&dir).contains(unknown));
            at
        };
        assert_eq!(r.game.tracker.picks().len(), picks_due(3));
        let looks = looks_until(&mut r, &mut env, t0, picked, picked + 12_000);
        let fast = (picked + 500..=picked + 5_000).step_by(500);
        let want: Vec<u64> =
            fast.chain([picked + 6_500, picked + 8_000, picked + 9_500, picked + 11_000]).collect();
        assert_eq!(looks, want, "clicked {clicked}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_pick_level_reached_alive_gets_a_look_in_the_pass_that_learns_it_then_one_each_half_second() {
    let dir = logs_dir("pace-level");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(styles(), "built in", &[]);
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // Levels 4 to 6, out fighting: no pick level, so the heartbeat only.
    let mut at = picked + 6_000;
    tick_until(&mut r, &mut env, t0, picked, at);
    let mut seen = Vec::new();
    for level in 4..=6 {
        env.build(level, false);
        seen.extend(looks_until(&mut r, &mut env, t0, at, at + 6_000));
        at += 6_000;
    }
    assert!(gaps(&seen).iter().all(|g| *g == 1_500), "{seen:?}");
    // Level 7: the next read learns it, and that pass looks, off the heartbeat; then a look each
    // half second while the pick is owed, however long.
    env.build(7, false);
    let learned = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, at, at + 20_000);
    seen.extend(looks.iter().filter(|l| **l < learned));
    let last = *seen.last().unwrap();
    assert!(learned - last < 1_500, "the heartbeat's next look is at {}", last + 1_500);
    let after: Vec<u64> = looks.iter().filter(|l| **l >= learned).map(|l| l - learned).collect();
    assert_eq!(after.first(), Some(&0), "{looks:?}");
    assert!(after.len() > 30 && gaps(&after).iter().all(|g| *g == 500), "{after:?}");
    let game = this_game(&dir);
    assert_eq!(game.matches("Level 7").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dead_the_reader_looks_each_half_second_owed_or_not_and_a_pick_level_gets_a_look_at_once() {
    let dir = logs_dir("pace-dead");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(styles(), "built in", &[]);
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    let mut at = picked + 6_000;
    tick_until(&mut r, &mut env, t0, picked, at);
    // Dead at level 6, nothing owed: a screen nobody expected comes while the shop is open.
    env.build(6, true);
    tick_until(&mut r, &mut env, t0, at, at + 2_000);
    at += 2_000;
    let mut seen = looks_until(&mut r, &mut env, t0, at, at + 6_000);
    assert!(seen.len() >= 12 && gaps(&seen).iter().all(|g| *g == 500), "{seen:?}");
    at += 6_000;
    // Level 7 while dead: the pass that learns it looks, off the half-second looks.
    env.build(7, true);
    let learned = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, at, at + 3_000);
    seen.extend(looks.iter().filter(|l| **l < learned));
    let last = *seen.last().unwrap();
    assert!(learned - last < 500, "the next half-second look is at {}", last + 500);
    assert!(looks.contains(&learned), "{learned} in {looks:?}");
    assert!(gaps(&looks).iter().all(|g| *g <= 500), "{looks:?}");
    // A surprise screen while dead: read at the next look, within half a second.
    let up = ocr_up(&mut r, &mut env, &ocr, t0, at + 3_000, three_cards().0.unwrap());
    assert!(up <= at + 3_500, "read at {up}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Put cards reading `lines` on the screen at `from` and tick until the reader has them up.
/// Returns when.
fn ocr_up(
    r: &mut Runner,
    env: &mut FakeEnv,
    ocr: &Script,
    t0: Instant,
    from: u64,
    lines: Vec<augur_core::matcher::Line>,
) -> u64 {
    *ocr.0.borrow_mut() = lines;
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    let mut at = from;
    while !r.game.tracker.cards_up() {
        assert!(at < from + 5_000, "no cards up by {at}");
        at = (r.tick(env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64).max(at + 1);
    }
    at
}

#[test]
fn a_screen_nobody_expected_well_before_a_pick_level_leaves_that_level_s_pick_owed() {
    let dir = logs_dir("pace-extend");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(styles(), "built in", &[]);
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen nobody expected at level 6, two of its names read, Blade Waltz picked: two picks
    // recorded, but only level 3's counts.
    env.build(6, false);
    tick_until(&mut r, &mut env, t0, first, first + 8_000);
    let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
    let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 8_000, lines);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, at + 200));
    let second = close_cards(&mut r, &mut env, t0, at + 200);
    ocr.0.borrow_mut().clear();
    assert_eq!((r.game.tracker.picks().len(), r.regular_picks()), (2, 1));
    // Level 7 well after that pick (`FAST_WINDOW`): its pick is owed, so the pace stays fast past
    // the window until that pick.
    tick_until(&mut r, &mut env, t0, second, second + 5_500);
    env.build(7, false);
    let learned = next_live(&r, t0);
    assert!(learned > second + 5_500 && learned < second + 8_000, "{second} {learned}");
    let looks = looks_until(&mut r, &mut env, t0, second + 5_500, learned + 9_000);
    let late: Vec<u64> = looks.iter().copied().filter(|&l| l > learned + 5_000).collect();
    assert!(late.len() >= 6 && late.windows(2).all(|w| w[1] - w[0] == 500), "{looks:?}");
    assert_eq!(r.pace(7, ms(t0, learned + 9_000)), Some(Pace::Owed));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pick_level_s_screen_picked_before_augur_reads_the_level_counts_for_it() {
    let dir = logs_dir("pace-stale-level");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // Level 7's screen picked while Augur still reads level 6: not due as it's recorded.
    env.build(6, false);
    tick_until(&mut r, &mut env, t0, first, first + 8_000);
    let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
    let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 8_000, lines);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, at + 200));
    let second = close_cards(&mut r, &mut env, t0, at + 200);
    ocr.0.borrow_mut().clear();
    assert_eq!(levels(&r), vec![true, false]);
    // Level 7 read within `FAST_WINDOW` of that pick: it counts for level 7 after all.
    env.build(7, false);
    let learned = next_live(&r, t0);
    assert!(learned < second + 5_000, "{second} {learned}");
    tick_until(&mut r, &mut env, t0, second, learned + 200);
    assert_eq!(levels(&r), vec![true, true]);
    assert_eq!(r.pace(7, ms(t0, learned + 6_000)), Some(Pace::Alive));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_event_s_screen_right_after_a_pick_never_counts_for_the_level_read_next() {
    let dir = logs_dir("pace-event-window");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    // Blade Waltz with HEAVY's id, and POWER: the event's cards.
    let mut pack = pack();
    pack.augments.iter_mut().find(|a| a.id == 4).unwrap().id = EVENT_CARDS[0];
    pack.augments.push(Augment {
        id: EVENT_CARDS[1],
        name: "POWER".into(),
        rarity: Rarity::Gold,
        tags: vec![],
    });
    let mut r = Runner::new(&ocr, pack, &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // The event's screen 1 s after level 3's pick, HEAVY picked.
    let lines = vec![line("Blade Waltz", 0.26), line("POWER", 0.74)];
    let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 1_000, lines);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, at + 200));
    let second = close_cards(&mut r, &mut env, t0, at + 200);
    ocr.0.borrow_mut().clear();
    assert_eq!(r.game.tracker.known(), vec![3, EVENT_CARDS[0]]);
    // Level 7 read within `FAST_WINDOW` of it: HEAVY stays the event's, and level 7's pick is
    // owed.
    env.build(7, false);
    let learned = next_live(&r, t0);
    assert!(learned < second + 5_000, "{second} {learned}");
    tick_until(&mut r, &mut env, t0, second, learned + 200);
    assert_eq!(r.game.counts.iter().map(|c| matches!(c, Counts::Event)).collect::<Vec<_>>(), [false, true]);
    assert_eq!(levels(&r), vec![true, false]);
    assert_eq!(r.pace(7, ms(t0, learned + 6_000)), Some(Pace::Owed));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether each pick the tracker holds this game counts for a pick level.
fn levels(r: &Runner) -> Vec<bool> {
    r.game.counts.iter().map(|c| *c == Counts::Level).collect()
}

#[test]
fn nothing_is_captured_before_the_level_is_known_or_while_league_is_behind() {
    let dir = logs_dir("idle");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.live = None;
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    assert!(!env.asked.iter().any(|a| a == "capture"), "the game hasn't answered: no level");
    env.level(3);
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: false });
    r.tick(&mut env, ms(t0, 2000));
    assert!(!env.asked.iter().any(|a| a == "capture"), "League is in the background");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pick_from_an_event_s_screen_leaves_the_pick_level_s_pick_owed_and_a_misread_card_counts() {
    let t0 = Instant::now();
    let dir = logs_dir("event-pick");
    // The pack with the first three cards' ids changed.
    let ids = |ids: [i64; 3]| {
        let mut pack = pack();
        for (a, id) in pack.augments.iter_mut().zip(ids) {
            a.id = id;
        }
        pack
    };
    // All three cards the event's: an event's screen. Only Symphony of War DOOM's: a pick
    // level's screen with a card misread as an event's, as in the Smolder game.
    let event = ids([EVENT_CARDS[1], EVENT_CARDS[2], EVENT_CARDS[0]]);
    let misread = ids([1, 2, EVENT_CARDS[3]]);
    for (pack, owed) in [(event.clone(), true), (misread, false), (pack(), false)] {
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let mut r = Runner::new(&ocr, pack, &dir, t0);
        let mut env = FakeEnv::default();
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        assert_eq!(r.game.tracker.picks().len(), 1);
        // Past the fast window after the pick: the level 3 pick is still owed after an event's.
        let pace = r.pace(3, ms(t0, picked + 6_000));
        assert_eq!(pace, Some(if owed { Pace::Owed } else { Pace::Alive }), "event {owed}");
    }
    // Cards hidden with no click, then another screen: an unknown pick, the event's on its
    // screen, else a pick level's.
    for (pack, owed) in [(event, true), (pack(), false)] {
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let mut r = Runner::new(&ocr, pack, &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        let hidden = close_cards(&mut r, &mut env, t0, 0);
        // Two cards changed: another screen, for both packs.
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, hidden, hidden + 500);
        assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
        assert_eq!(r.regular_picks(), if owed { 0 } else { 1 }, "event {owed}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_screen_closed_while_no_pick_is_due_is_an_extra_and_a_pick_level_s_screen_opened_late_counts() {
    let dir = logs_dir("extra-screens");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let screen = |ocr: &Script, env: &mut FakeEnv, names: [&str; 2]| {
        *ocr.0.borrow_mut() = vec![line(names[0], 0.26), line(names[1], 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
    };
    // A click on the third card, whose name these screens never read: an unknown pick.
    let unread_card = (CLIENT.x + 1300, CLIENT.y + 450);
    // Level 3's pick, then a screen right after it (an event's follow-up), closed with no pick
    // known.
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
    tick_until(&mut r, &mut env, t0, picked, picked + 1_000);
    assert!(r.game.tracker.cards_up());
    ocr.0.borrow_mut().clear();
    env.clicks = vec![unread_card];
    let closed = close_cards(&mut r, &mut env, t0, picked + 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3), Pick::Unknown]);
    assert_eq!((levels(&r), r.regular_picks()), (vec![true, false], 1));
    // The same cards back: that close wasn't a pick, and it leaves the count too.
    screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
    tick_until(&mut r, &mut env, t0, closed, closed + 1_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3)]);
    assert_eq!(levels(&r), vec![true]);
    ocr.0.borrow_mut().clear();
    env.clicks = vec![unread_card];
    let closed = close_cards(&mut r, &mut env, t0, closed + 1_000);
    assert_eq!(levels(&r), vec![true, false]);
    // Well past that close (`FAST_WINDOW`), level 7 reached, its screen opened only at level 9: it
    // counts.
    tick_until(&mut r, &mut env, t0, closed, closed + 6_000);
    let closed = closed + 6_000;
    env.build(9, false);
    tick_until(&mut r, &mut env, t0, closed, closed + 2_000);
    screen(&ocr, &mut env, ["Mystic Punch", "Blade Waltz"]);
    tick_until(&mut r, &mut env, t0, closed + 2_000, closed + 3_000);
    ocr.0.borrow_mut().clear();
    env.clicks = vec![unread_card];
    let closed = close_cards(&mut r, &mut env, t0, closed + 3_000);
    assert_eq!(levels(&r), vec![true, false, true]);
    assert_eq!(r.pace(9, ms(t0, closed + 6_000)), Some(Pace::Alive), "both pick levels' picks are in");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_extra_screen_held_past_a_pick_level_counts_in_its_place_and_the_total_stays_right() {
    let dir = logs_dir("extra-held");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let screen = |ocr: &Script, env: &mut FakeEnv, names: [&str; 2]| {
        *ocr.0.borrow_mut() = vec![line(names[0], 0.26), line(names[1], 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
    };
    // A click on the third card, whose name these screens never read: an unknown pick.
    let unread_card = (CLIENT.x + 1300, CLIENT.y + 450);
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // An extra screen first shown at level 6, still up when level 7 comes, then closed.
    env.build(6, false);
    tick_until(&mut r, &mut env, t0, picked, picked + 2_000);
    screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
    tick_until(&mut r, &mut env, t0, picked + 2_000, picked + 3_000);
    assert!(r.game.tracker.cards_up());
    env.build(7, false);
    tick_until(&mut r, &mut env, t0, picked + 3_000, picked + 5_000);
    assert_eq!(r.watcher.game().map(|g| g.level), Some(7));
    ocr.0.borrow_mut().clear();
    env.clicks = vec![unread_card];
    let closed = close_cards(&mut r, &mut env, t0, picked + 5_000);
    assert_eq!(levels(&r), vec![true, true], "due when it closed: it counts for level 7");
    // Level 7's own screen after it: the extra, by count.
    screen(&ocr, &mut env, ["Mystic Punch", "Blade Waltz"]);
    tick_until(&mut r, &mut env, t0, closed, closed + 1_000);
    ocr.0.borrow_mut().clear();
    env.clicks = vec![unread_card];
    let closed = close_cards(&mut r, &mut env, t0, closed + 1_000);
    assert_eq!(levels(&r), vec![true, true, false]);
    assert_eq!(r.regular_picks(), 2, "two pick levels, two picks: neither counted twice");
    assert_eq!(r.pace(7, ms(t0, closed + 6_000)), Some(Pace::Alive));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_augur_started_late_counts_its_first_screen_as_a_pick_level_s() {
    let dir = logs_dir("late-screen");
    let two = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
    let ocr = Script(std::cell::RefCell::new(two));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Augur comes in at level 12, with three picks due and none recorded; a screen closes
    // after a click on its card never read.
    in_mayhem_game(&mut env);
    env.build(12, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 1_000);
    ocr.0.borrow_mut().clear();
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    let closed = close_cards(&mut r, &mut env, t0, 1_000);
    assert_eq!((r.game.tracker.picks(), levels(&r)), (&[Pick::Unknown][..], vec![true]));
    assert_eq!(r.pace(12, ms(t0, closed + 6_000)), Some(Pace::Owed), "two more due");
    let _ = std::fs::remove_dir_all(&dir);
}
