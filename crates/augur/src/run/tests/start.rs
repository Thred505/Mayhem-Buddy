use super::*;
use crate::watch::tests::retitled;
use augur_core::styles::DestinyItem;

/// A Mayhem game from `t0` with `styles`: League in front at `CLIENT` with no cards up, the game's
/// clock at `clock` s in its answers, holding `held`. One pass at `t0`, which reads the game's first
/// answer.
fn start_game_with(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    clock: f64,
    held: &[(i64, u32)],
    styles: StylePack,
) {
    r.swap_styles(styles, "built in", &[]);
    in_mayhem_game(env);
    env.running(t0, clock);
    env.build_with(3, false, held);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_at(r, env, t0);
}

/// `start_game_with` and the start list (`start_styles`).
fn start_game(r: &mut Runner, env: &mut FakeEnv, t0: Instant, clock: f64, held: &[(i64, u32)]) {
    start_game_with(r, env, t0, clock, held, start_styles());
}

#[test]
fn two_starts_show_two_rows_and_either_set_bought_or_an_item_in_neither_ends_the_start() {
    for (name, held, line) in [
        ("start-two-best", &[(1036, 1), (3177, 1)][..], "Start gone: all bought"),
        ("start-two-popular", &[(1056, 1), (1042, 1), (1042, 1)][..], "Start gone: all bought"),
        ("start-two-off", &[(1036, 1), (1001, 1)][..], "Start gone: bought Boots"),
    ] {
        let dir = logs_dir(name);
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game_with(&mut r, &mut env, t0, 0.0, &[], two_start_styles());
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        let c = r.overlay().combo.filter(|c| c.title == "Start").expect("the Start");
        let rows: Vec<(Vec<&str>, Option<i16>, bool)> = (c.rows.iter())
            .map(|r| (r.items.iter().map(|i| i.item.name.as_str()).collect(), r.lift, r.popular))
            .collect();
        assert_eq!(
            rows,
            vec![
                (vec!["Long Sword", "Guardian's Blade"], Some(28), false),
                (vec!["Doran's Ring", "Dagger", "Dagger"], Some(4), true),
            ],
            "{name}"
        );
        env.build_with(3, false, &[(1036, 1)]);
        tick_until(&mut r, &mut env, t0, 10_000, 12_000);
        assert!(r.overlay().combo.is_some_and(|c| c.title == "Start"), "{name}: Long Sword is in a set");
        env.build_with(3, false, held);
        tick_until(&mut r, &mut env, t0, 12_000, 14_000);
        assert!(r.overlay().combo.is_none_or(|c| c.title != "Start"), "{name}");
        let game = this_game(&dir);
        assert_eq!(game.matches(line).count(), 1, "{game}");
        assert!(
            game.contains(
                "Start: Long Sword, Guardian's Blade (+2.8%); or Doran's Ring, Dagger, Dagger (+0.4%, popular) (at 0:"
            ),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_first_answer_without_your_entry_is_left_out_of_the_start() {
    let dir = logs_dir("start-late-champion");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(start_styles(), "built in", &[]);
    // The game's first answer has no entry for you yet: no champion, none of your items, no clock.
    in_mayhem_game(&mut env);
    env.live = Some((200, r#"{"activePlayer":{"level":1,"riotId":"Me#1"},"allPlayers":[]}"#.into()));
    tick_at(&mut r, &mut env, t0);
    assert_eq!(r.watcher.game().map(|g| g.champion), Some(None));
    // Your entry at 3 s, 3 s into the game, and the answers every 2 s from then: 9 s at 9 s, short
    // of 10, and 11 s at 11 s.
    env.running(t0, 0.0);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 3_000, 10_999);
    assert_eq!(start_left(&r), None);
    tick_until(&mut r, &mut env, t0, 10_999, 11_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    let game = this_game(&dir);
    assert_eq!(game.matches("Start baseline: holding nothing").count(), 1, "{game}");
    assert!(game.contains("Start: Doran's Ring, Dagger ×2 (at 0:11 of the game)\n"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_start_shows_10_s_into_the_game_on_its_clock_on_the_answer_that_says_so() {
    let dir = logs_dir("start-shows");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // The first answer comes 2.5 s into the game, with the cards up: Symphony of War is picked.
    let mut env = FakeEnv::default();
    env.running(t0, 2.5);
    r.swap_styles(start_styles(), "built in", &[]);
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    assert_eq!((picked, r.game.tracker.known()), (1_200, vec![3]), "Symphony of War is in no style");
    // The answers every 2 s: 8.5 s at 6 s, short of 10; 10.5 s at 8 s.
    let asked = tick_until(&mut r, &mut env, t0, picked, 7_999);
    assert_eq!(r.overlay(), Overlay::default(), "no tracker: nothing to track yet");
    assert!(!asked.contains(&7_500), "no wake of its own, 10 s after the first answer: {asked:?}");
    // Due on the answer at 8 s, and up on that same pass.
    let polls = |env: &FakeEnv| env.asked.iter().filter(|a| *a == LIVE_DATA).count();
    let before = polls(&env);
    tick_at(&mut r, &mut env, ms(t0, 8_000));
    assert_eq!(polls(&env), before + 1, "the pass at 8 s asks the game");
    let combo = r.overlay().combo.expect("the Start tracker on the pass whose answer says 10 s");
    assert_eq!((combo.title.as_str(), combo.expanded, combo.track.is_none()), ("Start", true, true));
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    let game = this_game(&dir);
    assert_eq!(game.matches("Start baseline: holding nothing").count(), 1, "{game}");
    assert_eq!(game.matches("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)").count(), 1, "{game}");
    tick_until(&mut r, &mut env, t0, 8_000, 20_000);
    assert_eq!(this_game(&dir).matches("Start:").count(), 1, "said once");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_cards_up_at_10_s_hold_the_start_until_they_go_and_its_90_s_count_from_then() {
    let dir = logs_dir("start-cards-first");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // The first answer 9 s into the game and the next 11 s in, so it's due at 2 s; the first cards
    // are up until 6.2 s.
    let mut env = FakeEnv::default();
    env.running(t0, 9.0);
    r.swap_styles(start_styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 6_000);
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.combo), (3, None), "due, but the cards are drawn");
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    assert_eq!(start_left(&r), None);
    // The first look without cards takes their marks down, and the Start tracker comes up.
    close_cards(&mut r, &mut env, t0, 6_200);
    assert_eq!(r.game.tracker.known(), vec![3]);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    assert_eq!(r.game.start.shown_into(), Some(Duration::from_millis(15_400)), "10 s, then 5.4 s of cards");
    assert_eq!(r.game.start.ends(), Some(ms(t0, 96_400)));
    let game = this_game(&dir);
    assert_eq!(game.matches("Start: Doran's Ring, Dagger ×2 (at 0:15 of the game)").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_start_held_by_the_cards_shows_when_a_click_leaves_them_unread() {
    // As the test above, but after the click their frame stays up unread (another screen): nothing is
    // drawn on it, so the Start shows beside it at once, and the pick lands as it goes.
    let dir = logs_dir("start-cards-unread");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    env.running(t0, 9.0);
    r.swap_styles(start_styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 0, 6_000);
    assert_eq!(start_left(&r), None, "due, but the cards are drawn");
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    assert_eq!(start_left(&r), None, "the click's own look still reads them");
    ocr.0.borrow_mut().clear();
    let (cards, w, h) = capture_of(&screen_with_cards(true));
    env.screen = Some(retitled(&cards, w, h, 255));
    tick_until(&mut r, &mut env, t0, 6_200, 6_400);
    assert!(r.overlay().cards.is_empty(), "no marks over the other screen");
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "beside the other screen");
    close_cards(&mut r, &mut env, t0, 6_400);
    assert_eq!(r.game.tracker.known(), vec![3]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_starter_bought_leaves_the_start_and_the_last_one_ends_it() {
    let dir = logs_dir("start-buys");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    env.build_with(3, false, &[(1042, 1)]);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 1)]), "one Dagger bought");
    env.build_with(3, false, &[(1042, 1), (1042, 1)]);
    tick_until(&mut r, &mut env, t0, 12_000, 14_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1)]));
    // One sold: it doesn't come back.
    env.build_with(3, false, &[(1042, 1)]);
    tick_until(&mut r, &mut env, t0, 14_000, 16_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1)]));
    env.build_with(3, false, &[(1042, 1), (1056, 1)]);
    tick_until(&mut r, &mut env, t0, 16_000, 18_000);
    assert_eq!(r.overlay(), Overlay::default(), "all bought: gone, and nothing else to track");
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    assert_eq!(game.matches("Start:").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_whole_start_bought_at_once_or_an_item_off_its_list_ends_the_start() {
    for (name, held, line) in [
        ("start-all", &[(1056, 1), (1042, 1), (1042, 1)][..], "Start gone: all bought"),
        ("start-off-list", &[(1001, 1)][..], "Start gone: bought Boots"),
    ] {
        let dir = logs_dir(name);
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert!(start_left(&r).is_some(), "{name}");
        env.build_with(3, false, held);
        tick_until(&mut r, &mut env, t0, 10_000, 12_000);
        assert_eq!(r.overlay(), Overlay::default(), "{name}");
        let game = this_game(&dir);
        assert_eq!(game.matches(line).count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_free_item_and_one_without_a_price_or_a_name_end_nothing_and_a_priced_one_is_named_by_the_game() {
    let dir = logs_dir("start-free");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    // Item 13 comes before the start is due, as in the games where it never showed: no line.
    let gift = r#","price":0,"displayName":"A gift""#;
    env.build_facts(3, false, &[(13, 1, gift)]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    // A free item the list doesn't name, one with no price and no name in the list, and Boots,
    // which the list names, given free: none is a buy.
    env.build_facts(
        3,
        false,
        &[
            (13, 1, gift),
            (9001, 1, r#","price":0,"displayName":"Mayhem charm""#),
            (9002, 1, r#","displayName":"Odd thing""#),
            (1001, 1, r#","price":0"#),
        ],
    );
    tick_until(&mut r, &mut env, t0, 10_000, 14_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "still up");
    // Cloth Armor, which the list doesn't name, bought: it ends the start, by the game's name.
    env.build_facts(3, false, &[(13, 1, gift), (1029, 1, r#","price":300,"displayName":"Cloth Armor""#)]);
    tick_until(&mut r, &mut env, t0, 14_000, 16_000);
    assert_eq!(r.overlay(), Overlay::default());
    // Once it's over, nothing more is said of free items.
    env.build_facts(3, false, &[(9003, 1, r#","price":0,"displayName":"Late charm""#)]);
    tick_until(&mut r, &mut env, t0, 16_000, 18_000);
    let game = this_game(&dir);
    let lines: Vec<&str> = game.lines().map(|l| &l[20..]).filter(|l| l.starts_with("Item ")).collect();
    assert_eq!(
        lines,
        [
            r#"Item 9001 ("Mayhem charm") is free, so it isn't a buy"#,
            r#"Item 9002 ("Odd thing") has no price and isn't in the item list, so it isn't a buy"#,
            r#"Item 1001 is free, so it isn't a buy"#,
        ],
        "{game}"
    );
    assert_eq!(game.matches("Start gone: bought Cloth Armor").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_potion_is_never_named_by_the_start_and_one_bought_ends_nothing() {
    let dir = logs_dir("start-potions");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // A Health Potion held at the first answer: named by the baseline line, not by the Start.
    start_game(&mut r, &mut env, t0, 0.0, &[(2003, 1)]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    // Potions bought while it shows, a Refillable and its mode copy too: still there.
    env.build_with(3, false, &[(2003, 3), (2031, 1), (772033, 1)]);
    tick_until(&mut r, &mut env, t0, 10_000, 14_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    // The rest bought beside the potions: all bought.
    env.build_with(3, false, &[(2003, 3), (1056, 1), (1042, 1), (1042, 1)]);
    tick_until(&mut r, &mut env, t0, 14_000, 16_000);
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert!(game.contains("Start baseline: holding Health Potion\n"), "{game}");
    assert!(game.contains("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)\n"), "{game}");
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    assert!(!game.contains("Start gone: bought") && !game.contains("Item "), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_start_of_only_potions_never_shows_and_the_answer_that_would_make_it_due_says_so() {
    let dir = logs_dir("start-only-potions");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let mut list = start_styles();
    list.champions.get_mut(&1).unwrap().builds[0].starters = vec![2003, 2003];
    r.swap_styles(list, "built in", &[]);
    in_mayhem_game(&mut env);
    env.running(t0, 0.0);
    env.build(3, false);
    tick_until(&mut r, &mut env, t0, 0, 20_000);
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert_eq!(game.matches("Start not shown: the starting items are only potions").count(), 1, "{game}");
    assert_eq!(game.matches("; GameStart 0.00; only potions at game 10.00\n").count(), 1, "{game}");
    assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_you_hold_at_the_first_answer_leaves_the_start_and_a_start_ended_first_says_so() {
    // A Dagger bought before the game's first answer: one Dagger left.
    let dir = logs_dir("start-held");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[(1042, 1)]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 1)]));
    let game = this_game(&dir);
    assert!(game.contains("Start baseline: holding Dagger\n"), "{game}");
    assert!(game.contains("Start: Doran's Ring, Dagger (at 0:10 of the game)"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
    // The whole start held at the first answer: never shown, and that answer says why.
    let dir = logs_dir("start-held-all");
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[(1056, 1), (1042, 1), (1042, 1)]);
    tick_until(&mut r, &mut env, t0, 0, 20_000);
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert!(game.contains("Start baseline: holding Doran's Ring, Dagger ×2"), "{game}");
    assert_eq!(game.matches("Start not shown: all bought before it showed").count(), 1, "{game}");
    assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
    // Boots bought before it's due.
    let dir = logs_dir("start-boots-first");
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    env.build_with(3, false, &[(1001, 1)]);
    tick_until(&mut r, &mut env, t0, 0, 20_000);
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert_eq!(game.matches("Start not shown: bought Boots first").count(), 1, "{game}");
    assert!(!game.contains("Start:"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn augur_started_mid_game_never_shows_the_start_and_says_when_it_came_in() {
    let dir = logs_dir("start-late");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // The game's first answer 2:31 into it, holding the whole start and an item given free; the
    // next, 2 s on, finds its clock running at 2:33.
    r.swap_styles(start_styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.running(t0, 151.0);
    let free = r#","price":0,"displayName":"Mayhem charm""#;
    env.build_facts(3, false, &[(1056, 1, ""), (1042, 1, ""), (1042, 1, ""), (9001, 1, free)]);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_at(&mut r, &mut env, t0);
    tick_until(&mut r, &mut env, t0, 0, 20_000);
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert!(game.contains("Start baseline: holding Doran's Ring, Dagger ×2"), "{game}");
    assert_eq!(game.matches("Start not shown: Augur came in at 2:33 of the game").count(), 1, "{game}");
    let clock = "Clock: first answer 151.00 at 0.0 s; running from 153.00 at 2.0 s; GameStart 0.00; came in at game 153.00\n";
    assert_eq!(game.matches(clock).count(), 1, "{game}");
    assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
    assert!(!game.contains("Item "), "a start that never shows says nothing of free items: {game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_start_goes_90_s_after_it_shows_on_a_wake_of_its_own() {
    let dir = logs_dir("start-cap");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(start_left(&r).is_some());
    // The polls and the looks are on a grid through 100 s: one late pass, after the polls due at
    // 12 s, moves them off it.
    tick_until(&mut r, &mut env, t0, 12_130, 99_000);
    assert!(start_left(&r).is_some(), "up at 99 s");
    let asked = tick_until(&mut r, &mut env, t0, 99_000, 100_300);
    assert!(asked.contains(&100_000), "a wake at the end, 10 + 90 s: {asked:?}");
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: 90 s").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_left_with_the_start_showing_logs_nothing_more_of_it() {
    let dir = logs_dir("start-game-left");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(start_left(&r).is_some());
    // The game ends with no other after it, well inside the 90 s. A late pass, after the polls
    // due at 12 s, first moves the client's polls off the cap's 100 s.
    let mut at = 12_130;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Game over"), "{log}");
    let asked = tick_until(&mut r, &mut env, t0, at, 110_000);
    assert_eq!(start_left(&r), None);
    assert!(!asked.contains(&100_000), "no wake for the cap of a game that is over: {asked:?}");
    let game = this_game(&dir);
    assert_eq!(game.matches("Clock:").count(), 1, "said when it showed, not again at the end: {game}");
    let log = read_log(&dir, "augur.log");
    assert!(!log.contains("Start gone"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_game_has_its_own_start() {
    let dir = logs_dir("start-new-game");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    // An item given free, said once in each game; the next game's answers don't name it.
    env.build_facts(3, false, &[(9001, 1, r#","price":0,"displayName":"Mayhem charm""#)]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(start_left(&r).is_some());
    env.build_facts(3, false, &[(9001, 1, r#","price":0"#)]);
    // The game ends and another starts, in under the 90 s: the session read at 16 s starts it, and
    // its first answer comes then.
    let mut at = 10_000;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        if id == 78 {
            // The new game's clock, from its first answer.
            env.running(ms(t0, 16_000), 0.0);
        }
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    // Its first cards, the right one clicked, then they close.
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 1_000);
    assert!(r.game.tracker.cards_up());
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, at + 1_000, at + 1_200);
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    ocr.0.borrow_mut().clear();
    tick_until(&mut r, &mut env, t0, at + 1_200, at + 2_400);
    assert_eq!(r.game.tracker.known(), vec![3]);
    assert_eq!(start_left(&r), None, "the new game's start waits for its own 10 s");
    tick_until(&mut r, &mut env, t0, at + 2_400, 25_999);
    assert_eq!(start_left(&r), None);
    tick_until(&mut r, &mut env, t0, 25_999, 26_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
    assert_eq!(log.matches("Start baseline:").count(), 2, "{log}");
    assert_eq!(log.matches("Start: Doran's Ring, Dagger ×2").count(), 2, "{log}");
    let free =
        [r#"Item 9001 ("Mayhem charm") is free, so it isn't a buy"#, "Item 9001 is free, so it isn't a buy"];
    assert_eq!(free.map(|line| log.matches(line).count()), [1, 1], "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_start_wins_over_the_dead_tracker_the_cards_over_the_start_and_no_starters_show_none() {
    let dir = logs_dir("start-cards");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(start_left(&r).is_some());
    // Dead while it shows: the Start tracker keeps the dead tracker's place.
    env.build(3, true);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "over the dead one");
    assert!(this_game(&dir).contains("Dead: Core build; buy Malignance"));
    env.build(3, false);
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 12_000, 14_000);
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.combo), (3, None), "the cards win");
    // They close: the Start tracker is back while its 90 s last.
    close_cards(&mut r, &mut env, t0, 14_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "back");
    let _ = std::fs::remove_dir_all(&dir);
    // Without starting items in the list, the same game shows nothing after the pick.
    let dir = logs_dir("start-none");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    env.running(t0, 0.0);
    r.swap_styles(styles(), "built in", &[]);
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, 20_000);
    assert_eq!(r.overlay(), Overlay::default());
    assert!(
        !r.game.start.open() && r.game.start.seen().crossed.is_some(),
        "settled at 10 s: nothing to show"
    );
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 20_000, 22_000);
    let game = this_game(&dir);
    assert!(game.contains("Start baseline: holding nothing"), "{game}");
    assert!(game.contains("; GameStart 0.00; no starting items at game 10.00\n"), "{game}");
    assert!(
        !game.contains("Start:") && !game.contains("Start gone") && !game.contains("Start not"),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_start_the_list_names_none_of_leaves_the_usual_tracker_and_says_nothing() {
    let dir = logs_dir("start-unnamed");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let mut list = start_styles();
    list.items.retain(|id, _| ![1056, 1042].contains(id));
    r.swap_styles(list, "built in", &[]);
    // Mystic Punch, the left card, starts the Punch loop.
    in_mayhem_game(&mut env);
    env.running(t0, 0.0);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_at(&mut r, &mut env, t0);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    tick_at(&mut r, &mut env, ms(t0, 200));
    let picked = close_cards(&mut r, &mut env, t0, 200);
    ocr.0.borrow_mut().clear();
    assert_eq!(r.game.tracker.known(), vec![1]);
    // It's due at 10 s, but there's nothing to list: the usual tracker stays.
    let punch_loop = |r: &Runner| r.overlay().combo.map(|c| (c.title, c.expanded));
    tick_until(&mut r, &mut env, t0, picked, 20_000);
    assert!(r.game.start.showing(ms(t0, 20_000)), "shown since 10 s, with nothing named");
    assert_eq!(punch_loop(&r), Some(("Punch loop".to_string(), false)), "while it shows");
    tick_until(&mut r, &mut env, t0, 20_000, 98_000);
    assert_eq!(punch_loop(&r), Some(("Punch loop".to_string(), false)), "after its 90 s");
    let game = this_game(&dir);
    assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Dead with no style started, holding Malignance as `copies` in one slot, with Rabadon's
/// Deathcap after it in the core build: the overlay (the tracker in it, and what the loop
/// compares before it publishes), and the "Live stats:" and "Dead:" lines.
fn dead_holding_malignance(copies: u32) -> (Overlay, Vec<String>) {
    let dir = logs_dir(&format!("stack-{copies}"));
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let mut list = styles();
    list.champions.get_mut(&1).unwrap().core_items.push(3089);
    list.items.insert(3089, "Rabadon's Deathcap".into());
    overlay_game(&mut r, &mut env, false, true);
    r.swap_styles(list, "built in", &[]);
    env.build_with(3, true, &[(3118, copies)]);
    tick_at(&mut r, &mut env, t0);
    let overlay = r.overlay();
    let game = this_game(&dir);
    let lines = game
        .lines()
        .filter_map(|l| l.find("Live stats:").or_else(|| l.find("Dead:")).map(|at| l[at..].to_string()))
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    (overlay, lines)
}

#[test]
fn a_stacked_item_counts_as_owned_once_in_the_tracker_and_the_logs() {
    let one = dead_holding_malignance(1);
    let combo = one.0.combo.as_ref().expect("the tracker while dead");
    assert_eq!(combo.items, vec![Item { id: 3089, name: "Rabadon's Deathcap".into() }], "Malignance owned");
    assert_eq!(
        one.1,
        vec!["Live stats: abilityHaste, critChance", "Dead: Core build; buy Rabadon's Deathcap"]
    );
    // The same overlay, so a stack alone publishes nothing new.
    assert_eq!(dead_holding_malignance(2), one, "two copies in one slot read as one owned item");
}

/// Weapon of Destiny picked from the left card at level 3, then dead holding `held` (each id with
/// its copies, one slot). Annie's Weapon of Destiny item is Rabadon's Deathcap, Zhonya's
/// Hourglass follows Malignance in her core build, and the list has each item's gold: the
/// overlay, and the "Live stats:" and "Dead:" lines, as `dead_holding_malignance` gives them.
fn dead_after_weapon_of_destiny(name: &str, held: &[(i64, u32)]) -> (Overlay, Vec<String>) {
    dead_after_weapon_of_destiny_with(name, held, |_| {})
}

/// `dead_after_weapon_of_destiny` with the list changed by `edit` first.
fn dead_after_weapon_of_destiny_with(
    name: &str,
    held: &[(i64, u32)],
    edit: impl Fn(&mut StylePack),
) -> (Overlay, Vec<String>) {
    let dir = logs_dir(name);
    let ocr = Script(std::cell::RefCell::new(vec![
        line("Weapon of Destiny", 0.26),
        line("Sneakerhead", 0.5),
        line("Symphony of War", 0.74),
    ]));
    let t0 = Instant::now();
    let mut pack = pack();
    let wod = Augment { id: 3081, name: "Weapon of Destiny".into(), rarity: Rarity::Gold, tags: vec![] };
    pack.augments.push(wod);
    let mut list = styles();
    let annie = list.champions.get_mut(&1).unwrap();
    (annie.wod, annie.core_items) = (vec![3089], vec![3118, 3157]);
    list.items.extend([
        (3089, "Rabadon's Deathcap".to_string()),
        (3157, "Zhonya's Hourglass".to_string()),
        (1058, "Needlessly Large Rod".to_string()),
    ]);
    list.item_gold.extend([(3089, 3500), (3118, 2700), (3157, 3250), (1058, 1200)]);
    edit(&mut list);
    let mut r = Runner::new(&ocr, pack, &dir, t0);
    r.swap_styles(list, "built in", &[]);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_at(&mut r, &mut env, t0);
    env.clicks = vec![(500, 450)];
    tick_at(&mut r, &mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    env.build_with(3, true, held);
    tick_at(&mut r, &mut env, ms(t0, at + 2000));
    let copies = held.iter().map(|(_, n)| *n as usize).sum();
    assert_eq!(r.game.build.as_ref().map(|(b, _)| b.items.len()), Some(copies), "each copy held");
    let overlay = r.overlay();
    let game = this_game(&dir);
    assert!(game.contains("Picked Weapon of Destiny"), "{game}");
    let lines = game
        .lines()
        .filter_map(|l| l.find("Live stats:").or_else(|| l.find("Dead:")).map(|at| l[at..].to_string()))
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    (overlay, lines)
}

#[test]
fn two_components_in_one_slot_dont_make_a_finished_item_for_weapon_of_destiny() {
    // Two Needlessly Large Rods cost 2,400 gold together, but neither is a finished item.
    let one = dead_after_weapon_of_destiny("wod-rod-1", &[(1058, 1)]);
    let combo = one.0.combo.as_ref().expect("the tracker while dead");
    let ids: Vec<i64> = combo.items.iter().map(|i| i.id).collect();
    assert_eq!((combo.destiny, ids), (true, vec![3089, 3118, 3157]), "the Weapon of Destiny item first");
    // The same overlay and lines, so a stack alone publishes nothing new.
    assert_eq!(dead_after_weapon_of_destiny("wod-rod-2", &[(1058, 2)]), one, "two in one slot");
}

#[test]
fn the_dead_line_names_the_weapon_of_destiny_item() {
    let (_, lines) = dead_after_weapon_of_destiny("wod-dead", &[]);
    let dead = "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance, Zhonya's Hourglass";
    assert_eq!(lines, vec!["Live stats: abilityHaste, critChance", dead]);
    // A finished item held: Weapon of Destiny has done its work, and nothing is marked.
    let (_, lines) = dead_after_weapon_of_destiny("wod-dead-done", &[(3118, 1)]);
    assert_eq!(lines[1], "Dead: Core build; buy Zhonya's Hourglass");
}

#[test]
fn a_destiny_item_from_the_best_alone_is_marked_on_the_dead_and_start_lines() {
    let (_, lines) = dead_after_weapon_of_destiny_with("wod-dead-best", &[], |list| {
        let annie = list.champions.get_mut(&1).unwrap();
        annie.wod.clear();
        annie.destiny = vec![DestinyItem { id: 3157, rate: Some(5000), built: false, best: true }];
    });
    assert_eq!(lines[1], "Dead: Core build; buy Zhonya's Hourglass (Destiny), Malignance");
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let mut styles = with_destiny_part(start_styles());
    let annie = styles.champions.get_mut(&1).unwrap();
    annie.wod.clear();
    annie.destiny = vec![DestinyItem { id: 4645, rate: Some(5360), built: false, best: true }];
    let (mut r, mut env, dir, t0) = destiny_game("start-destiny-best", &ocr, styles);
    pick_first_and_close(&mut r, &mut env, t0, 6_000);
    let game = this_game(&dir);
    assert!(game.contains("Start: Needlessly Large Rod (Destiny) (at 0:16 of the game)"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A path row of `items`, each (id, name, owned), with `lift`.
fn path_row(items: &[(i64, &str, bool)], lift: Option<i16>) -> PathRow {
    let items =
        items.iter().map(|&(id, name, owned)| RowItem { item: Item { id, name: name.into() }, owned });
    PathRow { items: items.collect(), lift, popular: false }
}

#[test]
fn the_dead_line_names_both_rows_with_their_lifts() {
    let unnamed = |id: i64| format!("item {id}");
    let tail = [
        (3085, "Runaan's Hurricane", false),
        (3031, "Infinity Edge", false),
        (3033, "Mortal Reminder", false),
    ];
    let row = |first: (i64, &'static str, bool), lift| {
        path_row(&[first].into_iter().chain(tail).collect::<Vec<_>>(), Some(lift))
    };
    let jinx = Dead {
        title: "Core build".into(),
        items: vec![3032, 3085, 3031, 3033],
        rows: vec![row((3032, "Yun Tal Wildarrows", false), 34), row((6676, "The Collector", false), 25)],
    };
    assert_eq!(
        dead_line(&jinx, None, &Leans::default(), 0, unnamed),
        "Dead: Core build; buy Yun Tal Wildarrows, Runaan's Hurricane, Infinity Edge, Mortal Reminder \
         (+3.4%); or The Collector, Runaan's Hurricane, Infinity Edge, Mortal Reminder (+2.5%)"
    );
    // One row: no "; or". A lift below zero has a true minus.
    let one = Dead { rows: vec![row((3032, "Yun Tal Wildarrows", false), -14)], ..jinx.clone() };
    assert_eq!(
        dead_line(&one, None, &Leans::default(), 0, unnamed),
        "Dead: Core build; buy Yun Tal Wildarrows, Runaan's Hurricane, Infinity Edge, Mortal Reminder \
         (\u{2212}1.4%)"
    );
}

#[test]
fn the_dead_line_leaves_out_what_you_own_and_a_style_row_has_no_lift() {
    let unnamed = |id: i64| format!("item {id}");
    let owned = Dead {
        title: "Core build".into(),
        items: vec![],
        rows: vec![
            path_row(&[(3118, "Malignance", true), (3089, "Rabadon's Deathcap", true)], Some(34)),
            path_row(&[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", true)], Some(0)),
        ],
    };
    assert_eq!(
        dead_line(&owned, None, &Leans::default(), 0, unnamed),
        "Dead: Core build; buy all owned (+3.4%); or Luden's Companion (0.0%)"
    );
    let style = Dead {
        title: "Punch loop · haste 85 / 135".into(),
        items: vec![3118],
        rows: vec![
            path_row(&[(3118, "Malignance", false)], None),
            path_row(&[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", false)], Some(25)),
        ],
    };
    assert_eq!(
        dead_line(&style, None, &Leans::default(), 0, unnamed),
        "Dead: Punch loop · haste 85 / 135; buy Malignance; or Luden's Companion, Rabadon's Deathcap \
         (+2.5%)"
    );
}

#[test]
fn the_dead_line_marks_weapon_of_destiny_s_item_on_the_first_row_only() {
    let unnamed = |id: i64| format!("item {id}");
    let dead = Dead {
        title: "Core build".into(),
        items: vec![3089, 3118],
        rows: vec![
            path_row(&[(3089, "Rabadon's Deathcap", false), (3118, "Malignance", false)], Some(34)),
            path_row(&[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", false)], Some(25)),
        ],
    };
    assert_eq!(
        dead_line(&dead, Some(3089), &Leans::default(), 0, unnamed),
        "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance (+3.4%); or Luden's Companion, \
         Rabadon's Deathcap (+2.5%)"
    );
}

#[test]
fn without_rows_the_dead_line_is_as_before() {
    let named = |id: i64| match id {
        3089 => "Rabadon's Deathcap".to_string(),
        3118 => "Malignance".to_string(),
        _ => format!("item {id}"),
    };
    let dead = Dead { title: "Core build".into(), items: vec![3089, 3118], rows: vec![] };
    assert_eq!(
        dead_line(&dead, None, &Leans::default(), 0, named),
        "Dead: Core build; buy Rabadon's Deathcap, Malignance"
    );
    assert_eq!(
        dead_line(&dead, Some(3089), &Leans::default(), 0, named),
        "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance"
    );
    let none = Dead { title: "Punch loop".into(), items: vec![], rows: vec![] };
    assert_eq!(dead_line(&none, None, &Leans::default(), 0, named), "Dead: Punch loop");
}

#[test]
fn a_dead_line_says_how_your_picks_lean_after_its_title() {
    let named = |id: i64| match id {
        3089 => "Rabadon's Deathcap".to_string(),
        _ => format!("item {id}"),
    };
    let dead = Dead { title: "AD build".into(), items: vec![3089], rows: vec![] };
    let led = Leans { counts: vec![(Family::Tank, 1), (Family::Ad, 2)], led: Some(Family::Ad) };
    let line = dead_line(&dead, None, &led, 0, named);
    assert_eq!(line, "Dead: AD build (picks lean Tank 1, AD 2; row 1 AD); buy Rabadon's Deathcap");
    let none = Dead { title: "Punch loop".into(), items: vec![], rows: vec![] };
    let one = Leans { counts: vec![(Family::Ap, 1)], led: None };
    assert_eq!(dead_line(&none, None, &one, 0, named), "Dead: Punch loop (picks lean AP 1)");
    assert_eq!(dead_line(&none, None, &Leans::default(), 0, named), "Dead: Punch loop");
}

#[test]
fn a_dead_line_says_how_many_finished_items_are_on_no_path() {
    let named = |id: i64| match id {
        3089 => "Rabadon's Deathcap".to_string(),
        _ => format!("item {id}"),
    };
    let dead = Dead { title: "AP build".into(), items: vec![3089], rows: vec![] };
    let none = Leans::default();
    let line = dead_line(&dead, None, &none, 2, named);
    assert_eq!(line, "Dead: AP build (2 items on no path); buy Rabadon's Deathcap");
    let tank = Leans { counts: vec![(Family::Tank, 1)], led: None };
    let line = dead_line(&dead, None, &tank, 1, named);
    assert_eq!(line, "Dead: AP build (picks lean Tank 1) (1 item on no path); buy Rabadon's Deathcap");
    assert_eq!(dead_line(&dead, None, &none, 0, named), "Dead: AP build; buy Rabadon's Deathcap");
}

#[test]
fn dead_with_item_paths_the_log_names_both_rows() {
    let dir = logs_dir("dead-paths");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    r.swap_styles(path_styles(), "built in", &[]);
    env.build_with(3, true, &[(3118, 1)]);
    tick_at(&mut r, &mut env, t0);
    let combo = r.overlay().combo.expect("the tracker while dead");
    assert_eq!(combo.rows.len(), 2, "{combo:?}");
    let game = this_game(&dir);
    let dead: Vec<&str> = game.lines().filter_map(|l| l.find("Dead:").map(|at| &l[at..])).collect();
    assert_eq!(
        dead,
        vec![
            "Dead: Core build; buy Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+3.4%); or \
             Luden's Companion, Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+2.5%)"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dead_holding_only_items_on_no_path_the_log_says_so() {
    let dir = logs_dir("dead-off-path");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    let mut styles = path_styles();
    // Horizon Focus: on neither path.
    styles.item_gold.insert(4628, 2700);
    r.swap_styles(styles, "built in", &[]);
    env.build_with(3, true, &[(4628, 1)]);
    tick_at(&mut r, &mut env, t0);
    let game = this_game(&dir);
    let dead: Vec<&str> = game.lines().filter_map(|l| l.find("Dead:").map(|at| &l[at..])).collect();
    assert_eq!(
        dead,
        vec![
            "Dead: Core build (1 item on no path); buy Malignance, Rabadon's Deathcap, Zhonya's Hourglass, \
             Void Staff (+3.4%); or Luden's Companion, Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+2.5%)"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dead_with_both_paths_down_to_the_same_items_the_log_names_one_row() {
    let dir = logs_dir("dead-same-rows");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    let mut styles = path_styles();
    // Luden's priced too, so both paths fit what you own.
    styles.item_gold.insert(6655, 2750);
    r.swap_styles(styles, "built in", &[]);
    // Malignance and Luden's owned: each path is down to Rabadon's, Zhonya's and Void Staff, and Annie
    // has no third path to show instead.
    env.build_with(3, true, &[(3118, 1), (6655, 1)]);
    tick_at(&mut r, &mut env, t0);
    let combo = r.overlay().combo.expect("the tracker while dead");
    assert_eq!(combo.rows.len(), 1, "{combo:?}");
    let game = this_game(&dir);
    let dead: Vec<&str> = game.lines().filter_map(|l| l.find("Dead:").map(|at| &l[at..])).collect();
    assert_eq!(
        dead,
        vec!["Dead: Core build; buy Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+3.4%)"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_loading_screen_whose_clock_stands_still_keeps_the_start_away_until_10_s_into_the_game() {
    let dir = logs_dir("start-loading");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(start_styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    // The loading screen: answers without your entry, then with it, the clock at 0.03 s for 40 s.
    let loading =
        r#"{"activePlayer":{"level":1,"riotId":"Me#1"},"allPlayers":[],"gameData":{"gameTime":0.03}}"#;
    env.live = Some((200, loading.into()));
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    env.clock = 0.03;
    env.build_facts(3, false, &[(9001, 1, r#","price":0,"displayName":"Mayhem charm""#)]);
    tick_until(&mut r, &mut env, t0, 10_000, 40_000);
    assert_eq!(start_left(&r), None, "not on the loading screen");
    assert!(!this_game(&dir).contains("Item 9001"), "nothing of free items before it's due");
    // Landed at 40 s: the clock runs from 0.5 s, and the answer at 50 s says 10.5 s.
    env.running(ms(t0, 40_000), 0.5);
    tick_until(&mut r, &mut env, t0, 40_000, 49_999);
    assert_eq!(start_left(&r), None);
    tick_until(&mut r, &mut env, t0, 49_999, 50_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    let game = this_game(&dir);
    assert!(game.contains("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)\n"), "{game}");
    let clock =
        "Clock: first answer 0.03 at 0.0 s; running from 2.50 at 42.0 s; GameStart 0.00; due at game 10.50\n";
    assert_eq!(game.matches(clock).count(), 1, "{game}");
    assert_eq!(game.matches(r#"Item 9001 ("Mayhem charm") is free"#).count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_whose_events_never_list_its_start_shows_none_and_says_so_at_its_end() {
    let dir = logs_dir("start-not-listed");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    r.swap_styles(start_styles(), "built in", &[]);
    in_mayhem_game(&mut env);
    env.game = Some(Running { from: t0, clock: 0.0, start: GameStart::NotListed });
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_until(&mut r, &mut env, t0, 0, 30_000);
    assert_eq!(start_left(&r), None);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 30_000, 32_000);
    let game = this_game(&dir);
    assert!(game.contains("Game over"), "{game}");
    let clock =
        "Clock: first answer 0.00 at 0.0 s; running from 2.00 at 2.0 s; GameStart not listed; not due\n";
    assert_eq!(game.matches(clock).count(), 1, "{game}");
    assert!(!game.contains("Start:") && !game.contains("Start not shown"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_back_from_a_reconnect_past_a_minute_says_so_and_shows_no_start() {
    let dir = logs_dir("start-reconnect");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 8_000);
    // The game reconnects: its clock stands at 9 s for two minutes.
    env.game = None;
    env.clock = 9.0;
    env.build(3, false);
    tick_until(&mut r, &mut env, t0, 8_000, 128_000);
    assert_eq!(start_left(&r), None);
    // Back, its clock running again: 2:10 at 130 s.
    env.running(ms(t0, 128_000), 128.0);
    tick_until(&mut r, &mut env, t0, 128_000, 132_000);
    assert_eq!(start_left(&r), None);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start not shown: the game came back at 2:10 of the game").count(), 1, "{game}");
    let clock = "Clock: first answer 0.00 at 0.0 s; running from 2.00 at 2.0 s; GameStart 0.00; came back at game 130.00\n";
    assert_eq!(game.matches(clock).count(), 1, "{game}");
    assert!(!game.contains("Start:"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_start_due_but_held_by_cards_to_the_game_s_end_says_it_was_due() {
    let dir = logs_dir("start-held-to-end");
    let ocr = Script(std::cell::RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    start_game(&mut r, &mut env, t0, 0.0, &[]);
    tick_until(&mut r, &mut env, t0, 0, 8_000);
    // Cards up from 8 s to the game's end: due at 10 s, never shown.
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 8_000, 12_000);
    assert!(
        r.game.start.open() && r.game.start.shown_into().is_none() && start_left(&r).is_none(),
        "due, held"
    );
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 12_000, 14_000);
    let game = this_game(&dir);
    assert!(game.contains("Game over"), "{game}");
    assert_eq!(game.matches("; GameStart 0.00; due at game 10.00\n").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cards of a first screen with Weapon of Destiny on the left, as the OCR reads them.
fn destiny_cards() -> Vec<augur_core::matcher::Line> {
    vec![line("Weapon of Destiny", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]
}

/// `styles` with Weapon of Destiny's item for Annie (Shadowflame) and its part, Needlessly Large
/// Rod (1,200), the one `start::destiny_set` picks.
fn with_destiny_part(mut styles: StylePack) -> StylePack {
    styles.champions.get_mut(&1).unwrap().wod = vec![4645];
    styles.items.extend([(4645, "Shadowflame".to_string()), (1058, "Needlessly Large Rod".to_string())]);
    styles.item_gold.extend([(4645, 3200), (1058, 1200)]);
    styles.parts.insert(1058, vec![4645]);
    styles
}

/// `styles` with `id` priced: on a Destiny start, only a priced buy off its part ends the Start.
fn with_price(mut styles: StylePack, id: i64) -> StylePack {
    styles.item_gold.insert(id, 800);
    styles
}

/// A game whose first cards, with Weapon of Destiny on the left, are up when the Start is due: the
/// first answer 9 s into the game, so due at the 2 s answer, and the cards up until 6 s. `styles`
/// gets the Destiny entries (`with_destiny_part`). Ticked to 6 s with the cards still up; the
/// click and the looks that close them are the test's. The runner, its env, its logs dir (the test
/// removes it) and its start time. `ocr` is the test's, holding `destiny_cards()`.
fn destiny_game<'a>(
    name: &str,
    ocr: &'a Script,
    styles: StylePack,
) -> (Runner<'a>, FakeEnv, crate::testkit::TempDir, Instant) {
    let (mut r, mut env, dir, t0) = destiny_start(name, ocr, styles);
    tick_until(&mut r, &mut env, t0, 0, 6_000);
    (r, env, dir, t0)
}

/// `destiny_game` before its first pass: the cards up from the start, for tests that buy or hide
/// before the 6 s mark.
fn destiny_start<'a>(
    name: &str,
    ocr: &'a Script,
    styles: StylePack,
) -> (Runner<'a>, FakeEnv, crate::testkit::TempDir, Instant) {
    let dir = logs_dir(name);
    let t0 = Instant::now();
    let mut pack = pack();
    pack.augments.push(Augment {
        id: augur_core::styles::WEAPON_OF_DESTINY,
        name: "Weapon of Destiny".into(),
        rarity: Rarity::Gold,
        tags: vec![],
    });
    let mut r = Runner::new(ocr, pack, &dir, t0);
    let mut env = FakeEnv::default();
    env.running(t0, 9.0);
    r.swap_styles(with_destiny_part(styles), "built in", &[]);
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    (r, env, dir, t0)
}

#[test]
fn a_weapon_of_destiny_pick_on_the_first_cards_starts_with_its_part_once_the_pick_lands() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0) = destiny_game("start-destiny", &ocr, start_styles());
    let o = r.overlay();
    assert_eq!((o.cards.len(), o.combo), (3, None), "due, but the cards are drawn");
    env.clicks = vec![(CLIENT.x + 592, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    // The first look without cards: the pick hasn't landed, so the Start waits for it.
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    tick_at(&mut r, &mut env, ms(t0, 6_400));
    assert_eq!((r.overlay().cards.len(), r.overlay().combo), (0, None), "no Start before the pick");
    assert!(!this_game(&dir).contains("Start:"), "no Start line yet");
    for at in [6_600, 6_800, 7_000, 7_200] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    assert_eq!(r.game.tracker.known(), vec![augur_core::styles::WEAPON_OF_DESTINY]);
    let combo = r.overlay().combo.expect("the Start once the pick lands");
    assert_eq!((combo.title.as_str(), combo.destiny), ("Start", true));
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    let game = this_game(&dir);
    let picked = game.find("Picked Weapon of Destiny").expect(&game);
    let said = game.find("Start: Needlessly Large Rod (Destiny) (at 0:16 of the game)").expect(&game);
    assert!(picked < said, "the pick, then the Start: {game}");
    env.build_with(3, false, &[(1058, 1)]);
    tick_at(&mut r, &mut env, ms(t0, 9_000));
    assert_eq!(r.overlay(), Overlay::default());
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `styles` with two Weapon of Destiny items for Annie, each with a part that fits: Shadowflame (the
/// most built) from Needlessly Large Rod, then Stormsurge from Hextech Alternator.
fn with_two_destiny_parts(styles: StylePack) -> StylePack {
    let mut styles = with_destiny_part(styles);
    styles.items.extend([(4646, "Stormsurge".to_string()), (3145, "Hextech Alternator".to_string())]);
    styles.item_gold.extend([(4646, 2900), (3145, 1100)]);
    styles.parts.insert(3145, vec![4646]);
    styles.champions.get_mut(&1).unwrap().destiny = vec![
        DestinyItem { id: 4645, rate: Some(5360), built: true, best: false },
        DestinyItem { id: 4646, rate: Some(5290), built: false, best: true },
    ];
    styles
}

#[test]
fn with_two_destiny_items_the_start_says_both_parts_and_either_one_bought_ends_it() {
    for (name, part) in [("start-destiny-two-rod", 1058), ("start-destiny-two-alternator", 3145)] {
        let ocr = Script(std::cell::RefCell::new(destiny_cards()));
        let (mut r, mut env, dir, t0) = destiny_game(name, &ocr, with_two_destiny_parts(start_styles()));
        pick_first_and_close(&mut r, &mut env, t0, 6_000);
        let combo = r.overlay().combo.expect("the Start once the pick lands");
        assert_eq!((combo.title.as_str(), combo.destiny, combo.leads.len()), ("Start", true, 2));
        assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1), ("Hextech Alternator", 1)]));
        let game = this_game(&dir);
        let said =
            "Start: Needlessly Large Rod (Destiny); or Hextech Alternator (Destiny) (at 0:16 of the game)";
        assert!(game.contains(said), "{game}");
        env.build_with(3, false, &[(part, 1)]);
        tick_at(&mut r, &mut env, ms(t0, 9_000));
        assert_eq!(r.overlay(), Overlay::default(), "{name}");
        let game = this_game(&dir);
        assert_eq!(game.matches("Start gone: all bought").count(), 1, "{name}: {game}");
        assert!(!game.contains("Start gone: bought"), "{name}: either part is the Start done: {game}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Click the first card, and let the cards go and the pick land: from `from` ms, the click's pass,
/// then the looks that close them. The time of the last look.
fn pick_first_and_close(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64) -> u64 {
    env.clicks = vec![(CLIENT.x + 592, CLIENT.y + 450)];
    tick_until(r, env, t0, from, from + 200);
    close_cards(r, env, t0, from + 200)
}

/// The Destiny cards back on screen and readable, in place of `unhide`'s three.
fn show_destiny_cards(env: &mut FakeEnv, ocr: &Script) {
    *ocr.0.borrow_mut() = destiny_cards();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
}

#[test]
fn with_the_destiny_start_another_buy_ends_it() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let styles = with_price(start_styles(), 1056);
    let (mut r, mut env, dir, t0) = destiny_game("start-destiny-buy", &ocr, styles);
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    // Passes with the Start showing and nothing changed: the `Start:` line already said the part.
    tick_until(&mut r, &mut env, t0, at, at + 1_000);
    assert!(!this_game(&dir).contains("Start now:"), "{}", this_game(&dir));
    env.build_with(3, false, &[(1056, 1)]);
    tick_until(&mut r, &mut env, t0, at + 1_000, at + 3_500);
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: bought Doran's Ring").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_priced_buy_before_the_destiny_pick_lands_ends_the_start_on_that_pass() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let styles = with_price(start_styles(), 1056);
    let (mut r, mut env, dir, t0) = destiny_start("start-destiny-early-buy", &ocr, styles);
    // Due at the 2 s answer; Doran's Ring is held from the 4 s answer, while the cards are still up.
    tick_until(&mut r, &mut env, t0, 0, 3_500);
    env.build_with(3, false, &[(1056, 1)]);
    tick_until(&mut r, &mut env, t0, 3_500, 6_000);
    env.clicks = vec![(CLIENT.x + 592, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    for at in [6_400, 6_600, 6_800, 7_000] {
        tick_at(&mut r, &mut env, ms(t0, at));
    }
    assert!(!this_game(&dir).contains("Start not shown"), "the pick hasn't landed");
    tick_at(&mut r, &mut env, ms(t0, 7_200));
    assert_eq!(r.game.tracker.known(), vec![augur_core::styles::WEAPON_OF_DESTINY]);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start not shown: bought Doran's Ring first").count(), 1, "{game}");
    assert!(!game.contains("Start:"), "no Start line: {game}");
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A game whose first cards are hidden (the first screen read, no pick) when the Start is due, and
/// its usual Start shown: the log says so. At `t0` + 3 s.
fn destiny_game_hidden<'a>(
    name: &str,
    ocr: &'a Script,
    styles: StylePack,
) -> (Runner<'a>, FakeEnv, crate::testkit::TempDir, Instant, u64) {
    let (mut r, mut env, dir, t0) = destiny_start(name, ocr, styles);
    tick_until(&mut r, &mut env, t0, 0, 1_200);
    let at = hide(&mut r, &mut env, ocr, t0, 1_200);
    tick_until(&mut r, &mut env, t0, at, 3_000);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "the usual Start");
    assert!(this_game(&dir).contains("Start: Doran's Ring, Dagger ×2"));
    (r, env, dir, t0, 3_000)
}

#[test]
fn a_usual_start_with_a_priced_buy_then_a_late_destiny_pick_ends_on_that_pass() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let styles = with_price(start_styles(), 1056);
    let (mut r, mut env, dir, t0, at) = destiny_game_hidden("start-destiny-late-buy", &ocr, styles);
    env.build_with(3, false, &[(1056, 1)]);
    tick_until(&mut r, &mut env, t0, at, 5_000);
    assert!(start_left(&r).is_some(), "Doran's Ring is on the usual list: still showing");
    show_destiny_cards(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 5_000, 6_000);
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    assert_eq!(r.game.tracker.known(), vec![augur_core::styles::WEAPON_OF_DESTINY], "{at}");
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: bought Doran's Ring").count(), 1, "{game}");
    assert!(!game.contains("Start now:"), "{game}");
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn on_a_destiny_start_a_small_buy_leaves_the_part_to_buy() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let mut styles = start_styles();
    styles.items.insert(1036, "Long Sword".to_string());
    let (mut r, mut env, dir, t0) = destiny_game("start-destiny-small", &ocr, styles);
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    // A Long Sword: the list prices nothing that small, so the part is still to buy.
    env.build_with(3, false, &[(1036, 1)]);
    tick_until(&mut r, &mut env, t0, at, at + 2_500);
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]), "still the Start with the part");
    assert!(!this_game(&dir).contains("Start gone"), "{}", this_game(&dir));
    env.build_with(3, false, &[(1036, 1), (1058, 1)]);
    tick_until(&mut r, &mut env, t0, at + 2_500, at + 5_000);
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_small_buy_before_the_destiny_pick_leaves_the_destiny_start() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0) = destiny_start("start-destiny-early-small", &ocr, start_styles());
    // Doran's Ring is held from the 4 s answer, while the cards are still up; the list doesn't price it.
    tick_until(&mut r, &mut env, t0, 0, 3_500);
    env.build_with(3, false, &[(1056, 1)]);
    tick_until(&mut r, &mut env, t0, 3_500, 6_000);
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    tick_until(&mut r, &mut env, t0, at, at + 1_000);
    assert_eq!(r.game.tracker.known(), vec![augur_core::styles::WEAPON_OF_DESTINY]);
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    let game = this_game(&dir);
    assert!(game.contains("Start: Needlessly Large Rod (Destiny) (at "), "{game}");
    assert!(!game.contains("Start not shown") && !game.contains("Start gone"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The list has Destiny's data, but another augment is picked: the usual Start, and an unpriced buy
/// off its sets ends it as it always did.
#[test]
fn without_a_destiny_pick_an_unpriced_buy_off_the_usual_sets_ends_the_start() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0) = destiny_game("start-no-destiny-small", &ocr, start_styles());
    // Sneakerhead, the middle card.
    env.clicks = vec![(CLIENT.x + 960, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    let at = close_cards(&mut r, &mut env, t0, 6_200);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    assert!(!r.game.tracker.known().contains(&augur_core::styles::WEAPON_OF_DESTINY));
    env.build_with(3, false, &[(1001, 1)]);
    tick_until(&mut r, &mut env, t0, at, at + 2_500);
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: bought Boots").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_destiny_pick_that_lands_after_the_start_line_says_what_it_shows_now_once() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0, _) = destiny_game_hidden("start-destiny-now", &ocr, start_styles());
    show_destiny_cards(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, 3_000, 6_000);
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    tick_until(&mut r, &mut env, t0, at, at + 4_000);
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    assert!(r.overlay().combo.is_some_and(|c| c.destiny));
    let game = this_game(&dir);
    assert_eq!(game.matches("Start now: Needlessly Large Rod (Destiny)").count(), 1, "{game}");
    assert_eq!(game.matches("Start: ").count(), 1, "the one Start line: {game}");
    env.build_with(3, false, &[(1058, 1)]);
    tick_until(&mut r, &mut env, t0, at + 4_000, at + 6_500);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    assert_eq!(game.matches("Start now:").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_two_sets_and_destiny_the_start_judges_only_destiny_s_part() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0) =
        destiny_game("start-destiny-two", &ocr, with_price(two_start_styles(), 1036));
    let at = pick_first_and_close(&mut r, &mut env, t0, 6_000);
    let combo = r.overlay().combo.expect("the Start");
    assert_eq!((combo.title.as_str(), combo.destiny, combo.rows.is_empty()), ("Start", true, true));
    assert_eq!(start_left(&r), left(&[("Needlessly Large Rod", 1)]));
    tick_until(&mut r, &mut env, t0, at, at + 1_000);
    assert!(!this_game(&dir).contains("Start now:"), "{}", this_game(&dir));
    env.build_with(3, false, &[(1036, 1)]);
    tick_until(&mut r, &mut env, t0, at + 1_000, at + 3_500);
    let game = this_game(&dir);
    assert!(!game.contains("Start now:"), "{game}");
    assert_eq!(game.matches("Start gone: bought Long Sword").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Guard: a Weapon of Destiny picked after the usual start was bought whole changes nothing.
#[test]
fn destiny_picked_after_the_start_was_bought_changes_nothing() {
    let ocr = Script(std::cell::RefCell::new(destiny_cards()));
    let (mut r, mut env, dir, t0) = destiny_game("start-destiny-after", &ocr, start_styles());
    // Sneakerhead, the middle card: the usual Start shows at the first look without cards.
    env.clicks = vec![(CLIENT.x + 960, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, 6_000, 6_200);
    let at = close_cards(&mut r, &mut env, t0, 6_200);
    assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
    env.build_with(3, false, &[(1056, 1), (1042, 2)]);
    tick_until(&mut r, &mut env, t0, at, 10_000);
    assert!(this_game(&dir).contains("Start gone: all bought"));
    // Later cards: Weapon of Destiny shared with the first, the others new.
    *ocr.0.borrow_mut() =
        vec![line("Weapon of Destiny", 0.26), line("Mystic Punch", 0.5), line("Blade Waltz", 0.74)];
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    let at = pick_first_and_close(&mut r, &mut env, t0, 12_000);
    tick_until(&mut r, &mut env, t0, at, at + 3_000);
    assert!(r.game.tracker.known().contains(&augur_core::styles::WEAPON_OF_DESTINY));
    assert_eq!(r.overlay().combo.filter(|c| c.title == "Start"), None);
    let game = this_game(&dir);
    assert_eq!(game.matches("Start: ").count(), 1, "{game}");
    assert_eq!(game.matches("Start gone").count(), 1, "{game}");
    assert!(!game.contains("Start now:") && !game.contains("Start not shown"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_start_past_four_items_says_how_many_more_come_as_you_buy() {
    let dir = logs_dir("start-more");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let mut styles = start_styles();
    styles.items.extend([
        (1036, "Long Sword".to_string()),
        (1054, "Doran's Shield".to_string()),
        (1055, "Doran's Blade".to_string()),
    ]);
    styles.champions.get_mut(&1).unwrap().builds[0].starters = vec![1001, 1056, 1042, 1042, 1036, 1054, 1055];
    start_game_with(&mut r, &mut env, t0, 0.0, &[], styles);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    let game = this_game(&dir);
    let line =
        "Start: Boots, Doran's Ring, Dagger ×2, Long Sword, and 2 more as you buy (at 0:10 of the game)\n";
    assert!(game.contains(line), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}
