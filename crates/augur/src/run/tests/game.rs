use super::*;

#[test]
fn a_mayhem_game_is_logged_with_a_pick_check_afterwards() {
    let dir = logs_dir("game");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.session("InProgress", 2400, 77);
    env.level(3);
    // A last look in an earlier game found no cards; this one starts without that.
    r.game.cards_gone = true;
    r.tick(&mut env, t0);
    assert_eq!(r.status(), Status::InGame);
    assert!(!r.game.cards_gone);
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 2000));
    assert_eq!(r.status(), Status::LeagueOpen);
    // The first try is 4 s after the end; the history isn't there yet.
    env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
    assert_eq!(r.tick(&mut env, ms(t0, 3000)), ms(t0, 4000));
    r.tick(&mut env, ms(t0, 6000));
    assert!(env.asked.iter().any(|a| a == "/lol-match-history/v1/games/77"));
    env.lcu.insert(
        "/lol-match-history/v1/games/77".into(),
        (
            200,
            r#"{"participantIdentities":[{"participantId":3,"player":{"puuid":"p-me"}}],
                    "participants":[{"participantId":3,"stats":{"playerAugment1":2,"playerAugment2":3}}]}"#
                .into(),
        ),
    );
    r.tick(&mut env, ms(t0, 15_999));
    assert!(this_game(&dir).contains("Game over"), "the check waits for its 10 s");
    r.tick(&mut env, ms(t0, 16_000));
    let game = this_game(&dir);
    for line in [
        "Mayhem game started",
        "Champion: Annie",
        "Level 3",
        "Game over. Picks recorded: none",
        "Pick check, game 77: 0 of 0 picks match",
        "  Also in the history, not recorded: Sneakerhead, Symphony of War",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    assert!(read_log(&dir, "augur.log").contains("Pick check, game 77"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pick_check_lines_up_around_the_history_s_extras_and_names_its_six_slots() {
    let dir = logs_dir("pick-check-extras");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    // As in the Pentakill games: the event's holder first (named), an event pick before the pick it
    // followed, and a full history without the last pick. 3170 and up aren't in the pack; other
    // ids the pack doesn't name print as they are.
    let recorded = [Pick::Known(1), Pick::Known(2), Pick::Known(3), Pick::Known(3170)];
    r.report_check(5, &recorded, &[3176, 2, 1, 3, 3177, 3178]);
    let log = read_log(&dir, "augur.log");
    let lines: Vec<&str> = log.lines().map(|l| &l[20..]).collect();
    assert_eq!(
        lines[lines.len() - 6..],
        [
            "Pick check, game 5: 3 of 4 picks match",
            "  1. Mystic Punch: match",
            "  2. Sneakerhead: match",
            "  3. Symphony of War: match",
            "  4. recorded augment 3170, not in the history, which keeps 6",
            "  Also in the history, not recorded: the Pentakill event (3176), augment 3177, augment 3178",
        ],
        "{log}"
    );
    // Seven picks recorded, five in the history: the history keeps six.
    let seven = [1, 2, 3, 1, 2, 3, 4].map(Pick::Known);
    r.report_check(7, &seven, &[1, 2, 3, 1, 2]);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("  6. recorded Symphony of War, not in the history, which keeps 6\n"), "{log}");
    assert!(log.contains("  7. recorded Blade Waltz, not in the history, which keeps 6\n"), "{log}");
    // A full history says nothing of its slots for a pick before the last one it has.
    r.report_check(
        8,
        &[Pick::Known(1), Pick::Unknown, Pick::Known(2), Pick::Known(3)],
        &[3176, 1, 2, 3, 3177, 3178],
    );
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Pick check, game 8: 3 of 4 picks match\n"), "{log}");
    assert!(log.contains("  2. recorded unknown, not in the history\n"), "{log}");
    // A history with room left says nothing of its slots.
    r.report_check(6, &[Pick::Known(1), Pick::Unknown], &[1]);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Pick check, game 6: 1 of 2 picks match\n"), "{log}");
    assert!(log.contains("  2. recorded unknown, not in the history\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gives_up_on_the_match_history_after_five_tries() {
    let dir = logs_dir("giveup");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
    env.session("InProgress", 2400, 77);
    r.tick(&mut env, t0);
    env.session("EndOfGame", 2400, 77);
    // Tries at 4, 14, 34, 64 and 124 s after the end.
    let mut now = ms(t0, 2000);
    while now < ms(t0, 130_000) {
        now = r.tick(&mut env, now);
    }
    let tries = env.asked.iter().filter(|a| a.as_str() == "/lol-match-history/v1/games/77").count();
    assert_eq!(tries, 5);
    assert!(this_game(&dir).contains("The match history didn't have game 77; no pick check"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_mayhem_game_counts_once_from_its_loading_screen() {
    let dir = logs_dir("games-counted");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    assert_eq!(r.games(), 0);
    env.lock = Some(lock());
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert_eq!(r.games(), 1, "the session's InProgress, before the game answers");
    // The session lost for three reads during the loading screen, then back with the same id:
    // the watcher starts the game again, but it's one game.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
    assert_eq!(r.games(), 1, "game 77 again");
    let mut at = 11_000;
    for (phase, id, games) in [("EndOfGame", 77, 1), ("Lobby", 0, 1), ("InProgress", 78, 2)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
        assert_eq!(r.games(), games, "{phase} {id}");
    }
    // A game in another queue isn't a Mayhem game.
    for (phase, queue, id) in [("EndOfGame", 2400, 78), ("Lobby", 2400, 0), ("InProgress", 450, 79)] {
        env.session(phase, queue, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    assert_eq!(r.games(), 2, "an ARAM game");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_counted_before_its_id_came_counts_once_when_it_starts_again_with_it() {
    let dir = logs_dir("games-id-later");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // The loading screen's first reads have no game id yet; then it comes.
    env.session("InProgress", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert_eq!(r.games(), 1);
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 2_000, 4_000);
    // The session lost for three reads, then back with that id: the watcher starts the game
    // again, but it's one game.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 4_000, 11_000);
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 11_000, 13_000);
    assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
    assert_eq!(r.games(), 1, "game 77, counted before its id came");
    // The next game counts.
    let mut at = 13_000;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    assert_eq!(r.games(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pick of card 2 from `at`, in a game already started: you die, the cards come, the click, they close.
/// Returns when the cards have closed.
fn pick_card_2(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, at: u64) -> u64 {
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    let closed = pick_at_a_death(r, env, ocr, t0, at, CLIENT.x + 1300);
    assert_eq!(r.game.tracker.known(), vec![3]);
    closed
}

/// A pick of card 1 from `at`, in a game already started: Blade Waltz, on cards that share only Symphony of
/// War with `three_cards()`, so they aren't that screen again. Returns when the cards have closed.
fn pick_blade_waltz(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, at: u64) -> u64 {
    *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Symphony of War", 0.74)];
    pick_at_a_death(r, env, ocr, t0, at, CLIENT.x + 592)
}

/// From `at`: you die and the cards OCR reads come up; once a death's look reads them, a click at `x`, then
/// they close and you're alive again. With nothing owed, a death is when the reader looks. Returns when the
/// cards have closed.
fn pick_at_a_death(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, at: u64, x: i32) -> u64 {
    answer_dead(env, true);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    // The next answer says it (2 s at most), and the death's looks start a second on.
    let read = tick_while(r, env, t0, at, at + 3_500, "read", |r, _, _| !r.game.tracker.cards_up());
    env.clicks = vec![(x, CLIENT.y + 450)];
    tick_until(r, env, t0, read, read + 200);
    env.screen = Some(capture_of(&screen_with_cards(false)).0);
    ocr.0.borrow_mut().clear();
    // Five looks without them, each half second while dead.
    tick_until(r, env, t0, read + 200, read + 3_000);
    answer_dead(env, false);
    read + 3_000
}

/// `env`'s Live Client answer with you `dead` or not, the rest of it as it is.
fn answer_dead(env: &mut FakeEnv, dead: bool) {
    let (status, body) = env.live.take().expect("a Live Client answer");
    let (from, to) = (format!(r#""isDead":{}"#, !dead), format!(r#""isDead":{dead}"#));
    assert!(body.contains(&from) || body.contains(&to), "an answer that says whether you're dead: {body}");
    env.live = Some((status, body.replacen(&from, &to, 1)));
}

/// The Live Client field-name files in `dir`, oldest first.
fn field_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("live-fields-") && n.ends_with(".txt"))
        .collect();
    names.sort();
    names
}

/// Give `env`'s Live Client answer an `augments` list under `activePlayer`: a field with "augment"
/// in its name, as a game that listed the picks would send.
fn with_augments(env: &mut FakeEnv) {
    let (status, body) = env.live.take().expect("a Live Client answer");
    let body = body.replacen(r#""activePlayer":{"#, r#""activePlayer":{"augments":[{"id":2}],"#, 1);
    env.live = Some((status, body));
}

#[test]
fn a_game_s_field_names_without_an_augment_field_are_said_and_not_saved() {
    let dir = logs_dir("live-fields-none");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 10_000);
    assert!(field_files(&dir).is_empty(), "{:?}", field_files(&dir));
    let log = read_log(&dir, "augur.log");
    let line = "Live Client fields: 15 names, not saved; with \"augment\" in the name: none";
    assert_eq!(log.matches("Live Client fields:").count(), 1, "{log}");
    assert_eq!(log.matches(line).count(), 1, "{line:?} in\n{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_answer_after_a_game_s_first_pick_saves_its_field_names_once_when_one_has_augment_in_it() {
    let dir = logs_dir("live-fields");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    with_augments(&mut env);
    // The cards came and went with answers before the pick: none saved yet.
    assert!(field_files(&dir).is_empty(), "{:?}", field_files(&dir));
    // The next answer after the pick (one `POLL_EVERY` on) is saved, and only that one.
    tick_until(&mut r, &mut env, t0, picked, picked + 2_000);
    let files = field_files(&dir);
    assert_eq!(files.len(), 1, "{files:?}");
    tick_until(&mut r, &mut env, t0, picked + 2_000, picked + 10_000);
    assert_eq!(field_files(&dir), files);
    let text = std::fs::read_to_string(dir.join(&files[0])).unwrap();
    assert!(text.starts_with("# Live Client field names, no values: 16\n"), "{text}");
    assert!(text.contains("\nactivePlayer.augments[].id\n"), "{text}");
    assert!(text.contains("\nactivePlayer.level\n") && text.contains("\nallPlayers[].items[]\n"), "{text}");
    for value in ["Me#1", "Annie", "KIWI"] {
        assert!(!text.contains(value), "{value} in\n{text}");
    }
    let log = read_log(&dir, "augur.log");
    let line = format!(
        "Live Client fields: 16 names saved to {}; with \"augment\" in the name: activePlayer.augments[].id",
        files[0]
    );
    assert_eq!(log.matches("Live Client fields:").count(), 1, "{log}");
    assert!(log.contains(&line), "{line:?} in\n{log}");
    // The client and the game lost a moment (a reconnect): the game starts again with its id, and a
    // pick in it saves no more.
    let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
    tick_until(&mut r, &mut env, t0, picked + 10_000, picked + 24_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    env.live = live;
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, picked + 24_000, picked + 26_000);
    assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
    let done = pick_blade_waltz(&mut r, &mut env, &ocr, t0, picked + 26_000);
    assert_eq!(r.game.tracker.known(), vec![3, 4], "the first pick carried");
    tick_until(&mut r, &mut env, t0, done, done + 10_000);
    assert_eq!(field_files(&dir), files, "the same game saves once");
    // The next game has no pick: no file for it.
    let mut at = done + 10_000;
    for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    tick_until(&mut r, &mut env, t0, at, at + 10_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, at + 10_000, at + 12_000);
    assert_eq!(field_files(&dir), files, "a game without a pick saves none");
    // The game after that has a pick: its own file.
    let mut at = at + 12_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 79)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
    }
    let done = pick_card_2(&mut r, &mut env, &ocr, t0, at);
    tick_until(&mut r, &mut env, t0, done, done + 10_000);
    let later = field_files(&dir);
    assert_eq!(later.len(), 2, "{later:?}");
    assert_eq!(later[0], files[0]);
    assert_eq!(read_log(&dir, "augur.log").matches("Live Client fields:").count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_pick_saves_no_field_names_and_the_known_one_after_it_does() {
    let dir = logs_dir("live-fields-unknown");
    let two = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
    let ocr = Script(std::cell::RefCell::new(two));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build_with(3, false, &[]);
    with_augments(&mut env);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    // A click on the card whose name was never read, then the cards go: an unknown pick, and
    // answers after it.
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, 200));
    let at = close_cards(&mut r, &mut env, t0, 200);
    ocr.0.borrow_mut().clear();
    assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
    tick_until(&mut r, &mut env, t0, at, at + 6_000);
    assert!(field_files(&dir).is_empty(), "{:?}", field_files(&dir));
    // The same cards are back (that close wasn't a pick: the next look, at a death, sees them), and a
    // click picks one.
    *ocr.0.borrow_mut() = three_cards().0.unwrap();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at + 6_000, at + 8_000);
    let done = pick_card_2(&mut r, &mut env, &ocr, t0, at + 8_000);
    assert!(read_log(&dir, "augur.log").contains("that close wasn't a pick"));
    tick_until(&mut r, &mut env, t0, done, done + 2_000);
    assert_eq!(field_files(&dir).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn field_names_that_can_t_be_written_are_said_once() {
    use std::os::unix::fs::PermissionsExt;
    let dir = logs_dir("live-fields-unwritable");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // augur.log is open by the pick; the folder then takes no new file.
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    with_augments(&mut env);
    let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    if std::fs::write(dir.join("probe"), "").is_ok() {
        // Root writes anyway: nothing to check.
        mode(0o755);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    tick_until(&mut r, &mut env, t0, picked, picked + 10_000);
    mode(0o755);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Live Client fields: couldn't save them: ").count(), 1, "{log}");
    assert!(field_files(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_match_history_check_waits_out_a_client_that_is_restarting() {
    let dir = logs_dir("restart");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    r.tick(&mut env, t0);
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 2000));
    // The client goes away for the first try (at 6 s) and is back for the second (at 16 s).
    env.lock = None;
    env.lcu.clear();
    let mut now = ms(t0, 3000);
    while now < ms(t0, 12_000) {
        now = r.tick(&mut env, now);
    }
    env.lock = Some(lock());
    env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
    env.lcu.insert(
        "/lol-match-history/v1/games/77".into(),
        (
            200,
            r#"{"participantIdentities":[{"participantId":3,"player":{"puuid":"p-me"}}],
                    "participants":[{"participantId":3,"stats":{"playerAugment1":2}}]}"#
                .into(),
        ),
    );
    env.session("EndOfGame", 2400, 77);
    while now < ms(t0, 30_000) {
        now = r.tick(&mut env, now);
    }
    let game = this_game(&dir);
    assert!(game.contains("Pick check, game 77"), "{game}");
    assert!(!game.contains("didn't have game"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_game_s_pick_check_looks_for_the_account_that_played_it() {
    let dir = logs_dir("two-accounts");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // Game 77 on one account, then game 78 on another, signed in to the same client.
    for (g, (id, puuid)) in [(77, "p-one"), (78, "p-two")].into_iter().enumerate() {
        let at = g as u64 * 60_000;
        env.lcu.insert(CURRENT_SUMMONER.into(), (200, format!(r#"{{"puuid":"{puuid}"}}"#)));
        let history = format!(
            r#"{{"participantIdentities":[{{"participantId":3,"player":{{"puuid":"{puuid}"}}}}],
                    "participants":[{{"participantId":3,"stats":{{"playerAugment1":2}}}}]}}"#
        );
        env.lcu.insert(format!("/lol-match-history/v1/games/{id}"), (200, history));
        env.session("InProgress", 2400, id);
        r.tick(&mut env, ms(t0, at));
        env.session("EndOfGame", 2400, id);
        // The first try at the match history, 4 s after the end.
        let mut now = ms(t0, at + 2000);
        while now < ms(t0, at + 8000) {
            now = r.tick(&mut env, now);
        }
        let game = this_game(&dir);
        assert!(game.contains(&format!("Pick check, game {id}: 0 of 0 picks match")), "game {id}:\n{game}");
    }
    let reads = env.asked.iter().filter(|a| *a == CURRENT_SUMMONER).count();
    assert_eq!(reads, 2, "the account is read once a game");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_the_logs_takes_every_file_augur_made_and_leaves_augur_log_one_line() {
    let dir = logs_dir("clear");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // An earlier version's game log, the last run's augur.log, a band, and a file Augur doesn't make.
    for (name, bytes) in [
        ("game-000000000000001.log", 1000),
        ("augur.old.log", 500),
        ("band-000000000000002.png", 300),
        ("notes.txt", 10),
    ] {
        std::fs::write(dir.join(name), vec![b'x'; bytes]).unwrap();
    }
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, t0);
    assert_eq!(r.view().cleared, 0);
    r.clear_logs();
    let names = names(&dir);
    assert!(names.iter().all(|n| !n.starts_with("game-")), "no game log is left: {names:?}");
    assert!(dir.join("notes.txt").exists() && !dir.join("augur.old.log").exists());
    assert!(!dir.join("band-000000000000002.png").exists());
    let augur = std::fs::read_to_string(dir.join("augur.log")).unwrap();
    assert_eq!(augur.lines().count(), 1, "{augur}");
    // Three deleted, and augur.log emptied.
    assert!(augur.trim_end().ends_with("Logs cleared: 4 files, 0.0 MB"), "{augur}");
    assert_eq!(r.view().cleared, 1, "the main window sees it");
    // augur.log goes on.
    r.say("After the clear");
    let augur = std::fs::read_to_string(dir.join("augur.log")).unwrap();
    assert!(augur.ends_with(" After the clear\n") && augur.lines().count() == 2, "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clear_logs_leaves_the_options_file_alone() {
    // Augur's folder: the logs in `logs`, the options beside it.
    let app = logs_dir("clear-options");
    let logs = app.join("logs");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &logs, Instant::now());
    let names = ["settings.json", "settings.bad.json", "settings.json.tmp"];
    for name in names {
        std::fs::write(app.join(name), name).unwrap();
        // The same names in the logs folder: not names Augur makes there.
        std::fs::write(logs.join(name), name).unwrap();
    }
    r.clear_logs();
    for name in names {
        assert_eq!(std::fs::read(app.join(name)).unwrap(), name.as_bytes(), "{name}");
        assert!(logs.join(name).exists(), "logs/{name}");
    }
    let _ = std::fs::remove_dir_all(&app);
}

#[test]
fn games_leave_no_file_but_augur_log() {
    let dir = logs_dir("keep");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    for g in 0..22u64 {
        env.session("InProgress", 2400, 0);
        r.tick(&mut env, ms(t0, g * 10_000));
        env.session("EndOfGame", 2400, 0);
        r.tick(&mut env, ms(t0, g * 10_000 + 2000));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(names(&dir), ["augur.log"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_logs_folder_that_cant_be_made_leaves_the_logs_off_and_the_game_followed() {
    let root = logs_dir("logs-off");
    std::fs::create_dir_all(&root).unwrap();
    // A regular file in the logs folder's path: the folder can't be made.
    std::fs::write(root.join("file"), "not a folder").unwrap();
    let dir = root.join("file").join("logs");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    assert_eq!(r.view().data, "Patch 16.22 · logs off");
    r.swap_styles(styles(), "built in", &[]);
    assert_eq!(r.view().data, "Patch 16.22 · 1 play style · logs off");
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    r.tick(&mut env, t0);
    assert_eq!(r.status(), Status::ReadingCards);
    env.clicks = vec![(960, 450)];
    r.tick(&mut env, ms(t0, 200));
    close_cards(&mut r, &mut env, t0, 200);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    assert!(!dir.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn logs_off_at_startup_come_on_at_a_game_s_start_once_they_can() {
    let root = logs_dir("logs-later");
    std::fs::create_dir_all(&root).unwrap();
    // A regular file in the logs folder's path: the folder can't be made, for now.
    std::fs::write(root.join("file"), "not a folder").unwrap();
    let dir = root.join("file").join("logs");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    assert!(!r.view().logs_on);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 10_000);
    assert!(!r.view().logs_on, "still can't: the game goes on");
    // The way is clear mid-game: no tick tries again (one try a game's start), so the logs stay
    // off, and nothing is made, until the next game starts.
    std::fs::remove_file(root.join("file")).unwrap();
    tick_until(&mut r, &mut env, t0, 10_000, 20_000);
    assert!(!r.view().logs_on && !dir.exists(), "tried once a game, not once a tick");
    env.session("EndOfGame", 2400, 0);
    tick_until(&mut r, &mut env, t0, 20_000, 22_000);
    assert!(!dir.exists());
    env.session("InProgress", 2400, 0);
    tick_until(&mut r, &mut env, t0, 22_000, 24_000);
    assert!(r.view().logs_on, "the next game's start opened augur.log");
    let augur = read_log(&dir, "augur.log");
    let late = format!(
        " Augur {}: following League. Logs on from this game: augur.log couldn't be made at startup\n",
        env!("CARGO_PKG_VERSION")
    );
    let (on, started) =
        (augur.find(&late).expect(&augur), augur.find(" Mayhem game started\n").expect(&augur));
    assert!(on < started, "the version first: {augur}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_last_three_runs_augur_logs_are_kept() {
    let dir = logs_dir("last-run");
    std::fs::create_dir_all(&dir).unwrap();
    // Each line past its date and time.
    let lines = |n: &str| -> Vec<String> {
        std::fs::read_to_string(dir.join(n)).unwrap().lines().map(|l| l[20..].to_string()).collect()
    };
    std::fs::write(dir.join("augur.log"), "2026-12-05 21:04:09 the last run stopped here\n").unwrap();
    let ocr = FakeOcr(None);
    // Five starts, each saying its number.
    for n in 1..=5 {
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        r.say(&format!("run {n}"));
    }
    assert_eq!(lines("augur.log"), ["run 5"]);
    assert_eq!(lines("augur.old.log"), ["run 4"]);
    assert_eq!(lines("augur.old-2.log"), ["run 3"]);
    assert_eq!(lines("augur.old-3.log"), ["run 2"]);
    assert!(!dir.join("augur.old-4.log").exists());
    // An augur.log that can't be moved aside is started over: with augur.old.log and augur.old-2.log
    // folders that aren't empty (they can't be replaced) and augur.old-3.log a file, no move works.
    for name in ["augur.old.log", "augur.old-2.log"] {
        std::fs::remove_file(dir.join(name)).unwrap();
        std::fs::create_dir(dir.join(name)).unwrap();
        std::fs::write(dir.join(name).join("held"), "x").unwrap();
    }
    Runner::new(&ocr, pack(), &dir, Instant::now()).say("a run after that");
    assert_eq!(lines("augur.log"), ["a run after that"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_end_says_its_resources_and_their_change_since_the_last_game() {
    let dir = logs_dir("resources");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = Resources {
        gdi: 52,
        gdi_most: 61,
        user: 38,
        user_most: 40,
        private: 97 << 20,
        private_most: 131 << 20,
    };
    let mut env = FakeEnv { lock: Some(lock()), resources: Some(first), ..FakeEnv::default() };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    let line = first.line(None);
    let (game, augur) = (this_game(&dir), read_log(&dir, "augur.log"));
    assert_eq!((game.matches(&line).count(), augur.matches(&line).count()), (1, 1), "{game}");
    // After the reader's lines.
    assert!(game.find("Card reader: ").unwrap() < game.find(&line).unwrap(), "{game}");
    // A game the system doesn't say for: no line.
    env.resources = None;
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 6_000, 10_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    assert_eq!(read_log(&dir, "augur.log").matches("Resources at the game's end").count(), 1);
    // The next game that has one: its change is from the first game's.
    let third = Resources { gdi: 55, private: 99 << 20, ..first };
    env.resources = Some(third);
    env.session("InProgress", 2400, 79);
    tick_until(&mut r, &mut env, t0, 12_000, 16_000);
    env.session("EndOfGame", 2400, 79);
    tick_until(&mut r, &mut env, t0, 16_000, 18_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Resources at the game's end").count(), 2, "{augur}");
    assert!(augur.contains(&third.line(Some(&first))), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

const MB: u64 = 1 << 20;

/// A game's resources, with only the memory set.
fn held(private: u64, most: u64) -> Resources {
    Resources { private, private_most: most, ..Resources::default() }
}

fn split() -> Memory {
    Memory {
        private: 111 * MB,
        largest: vec![20 * MB, 8 * MB],
        big: 1,
        found: vec![],
        shown: vec![],
        counts: None,
        heap: Some((61 * MB, 70 * MB)),
        heaps: 3,
        handles: 412,
        atlas: Some((16384, 64)),
        overlay: None,
        ram: None,
        working: None,
        read: Duration::from_millis(3),
    }
}

/// An engine that counts its runs and reads nothing.
struct Runs(std::cell::Cell<usize>);

impl Ocr for Runs {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        self.0.set(self.0.get() + 1);
        Some(vec![])
    }
    fn max_side(&self) -> u32 {
        2600
    }
}

/// `tick_until`, giving the time of the last pass in it that ran OCR.
fn last_run(
    r: &mut Runner,
    env: &mut FakeEnv,
    ocr: &Runs,
    t0: Instant,
    from: u64,
    until: u64,
) -> Option<u64> {
    let (mut at, mut last) = (from, None);
    loop {
        let runs = ocr.0.get();
        let next = tick_at(r, env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        if ocr.0.get() > runs {
            last = Some(at);
        }
        if at >= until {
            return last;
        }
        at = next.clamp(at + 1, until);
    }
}

/// Passes from `from` ms until the game is over; the time of the pass that ended it.
fn until_over(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64) -> u64 {
    let mut at = from;
    while r.status() == Status::InGame {
        let next = tick_at(r, env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        if r.status() != Status::InGame {
            return at;
        }
        at = next.max(at + 1);
        assert!(at < from + 10_000, "the game didn't end");
    }
    at
}

#[test]
fn the_start_line_follows_mayhem_game_started_and_is_said_once_a_game() {
    let dir = logs_dir("start-line");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = held(98 * MB, 141 * MB);
    let mut env = FakeEnv { lock: Some(lock()), resources: Some(first), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    let line = crate::resources::start_line(&first, None, None);
    let (game, augur) = (this_game(&dir), read_log(&dir, "augur.log"));
    assert_eq!((game.matches(&line).count(), augur.matches(&line).count()), (1, 1), "{augur}");
    // Right after the game's start.
    let after =
        |log: &str| log[log.find("Mayhem game started").unwrap()..].lines().nth(1).map(str::to_string);
    assert_eq!(after(&game).as_deref().map(|l| l.ends_with(&line)), Some(true), "{game}");
    assert_eq!(after(&augur).as_deref().map(|l| l.ends_with(&line)), Some(true), "{augur}");
    // The same game started again says it again: the line is about memory now.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Mayhem game started").count(), 2, "started again");
    assert_eq!(augur.matches("Memory at the game's start").count(), 2, "{augur}");
    // The next game's change is from this game's end.
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 11_000, 13_000);
    let second = held(104 * MB, 150 * MB);
    env.resources = Some(second);
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 13_000, 15_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory at the game's start").count(), 3, "{augur}");
    assert!(augur.contains(&crate::resources::start_line(&second, Some(&first), None)), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_memory_line_follows_the_resources_line_once_a_game() {
    let dir = logs_dir("memory-line");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = held(97 * MB, 131 * MB);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(first), memory: Some(split()), ..FakeEnv::default() };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    let (game, augur) = (this_game(&dir), read_log(&dir, "augur.log"));
    for log in [&game, &augur] {
        assert_eq!(log.matches("Memory after the trim: ").count(), 1, "{log}");
        let at = |text: &str| log.find(text).unwrap_or_else(|| panic!("{text:?} in {log}"));
        assert!(at("Card reader: ") < at("Resources at the game's end"), "{log}");
        assert!(at("Resources at the game's end") < at("Memory after the trim: "), "{log}");
        // The views as `Memory::line` gives them, then the OCR part and the read.
        assert!(log.contains("Memory after the trim: 111 MB private in all, the largest blocks 20 and 8 MB (1 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; "), "{log}");
    }
    // The next game says its own.
    env.memory = Some(Memory { private: 120 * MB, ..split() });
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 6_000, 10_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, 10_000, 12_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory after the trim: ").count(), 2, "{augur}");
    assert!(augur.contains("Memory after the trim: 120 MB private in all"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_game_s_readings_name_each_allocation_s_first_reading() {
    use crate::walk::Allocation;
    let dir = logs_dir("memory-births");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut before = Memory {
        found: vec![Allocation { base: 0x10, committed: 30 * MB, reserved: 32 * MB, heap: None }],
        ..split()
    };
    r.see_memory(&mut before, crate::allocs::ReadAt::Windows);
    let found = vec![
        Allocation { base: 0x10, committed: 30 * MB, reserved: 32 * MB, heap: None },
        Allocation { base: 0x20, committed: 9 * MB, reserved: 9 * MB, heap: None },
    ];
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(Memory { found, ..split() }),
        ..FakeEnv::default()
    };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    let augur = read_log(&dir, "augur.log");
    let start = augur.lines().find(|l| l.contains("Memory at the game's start: ")).expect("start line");
    assert!(
        start.contains("the largest allocations 30 of 32 MB (since the windows) and 9 of 9 MB ("),
        "{start}"
    );
    let end = augur.lines().find(|l| l.contains("Memory after the trim: ")).expect("end line");
    // The 9 MB one keeps the reading that first saw it, whichever came first in `overlay_game`.
    let birth = start.split("9 of 9 MB (").nth(1).and_then(|s| s.split(')').next()).expect("a birth");
    assert!(end.contains(&format!("9 of 9 MB ({birth})")), "{end}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_memory_lines_or_walks_when_the_system_doesnt_say() {
    let dir = logs_dir("memory-none");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // No resources: none of the lines, whatever the split would say, and no walk a second after the end
    // (ticked past it).
    let mut env = FakeEnv { lock: Some(lock()), memory: Some(split()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 8_000);
    let augur = read_log(&dir, "augur.log");
    assert!(augur.contains("Game over."), "{augur}");
    for text in [
        "Memory at the game's start",
        "Resources at the game's end",
        "Memory after the trim",
        "Memory a second after",
    ] {
        assert!(!augur.contains(text), "{text:?} in {augur}");
    }
    // Resources but no split: the start and Resources lines, no memory line and no walk.
    (env.resources, env.memory) = (Some(held(97 * MB, 131 * MB)), None);
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 8_000, 12_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, 12_000, 16_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory at the game's start").count(), 1, "{augur}");
    assert_eq!(augur.matches("Resources at the game's end").count(), 1, "{augur}");
    assert!(!augur.contains("Memory after the trim"), "{augur}");
    assert!(!augur.contains("Memory a second after"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ticks at the times the loop asks for, from `from` ms, until `done`: that pass's time and the wake it asked for.
/// Fails if `done` hasn't come within a minute.
fn pass_when(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    from: u64,
    done: impl Fn(&Runner) -> bool,
) -> (u64, u64) {
    let mut at = from;
    loop {
        assert!(at < from + 60_000, "not done by {at} ms");
        let next = tick_at(r, env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        if done(r) {
            return (at, next);
        }
        at = next.max(at + 1);
    }
}

#[test]
fn the_start_line_carries_the_walk() {
    let dir = logs_dir("start-walk");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = held(97 * MB, 131 * MB);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(first), memory: Some(split()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    let line = crate::resources::start_line(&first, None, Some(&split()));
    assert!(line.ends_with("overlay not seen; read in 3 ms"), "{line}");
    assert_eq!(read_log(&dir, "augur.log").matches(&line).count(), 1, "{}", read_log(&dir, "augur.log"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_after_the_game_s_end_memory_is_walked_once_more() {
    let dir = logs_dir("after-end-walk");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = held(97 * MB, 131 * MB);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(first), memory: Some(split()), ..FakeEnv::default() };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    let (end, next) = pass_when(&mut r, &mut env, t0, 4_000, |r| r.watcher.game().is_none());
    // The loop wakes for it.
    assert_eq!(next, end + 1_000);
    let line = crate::resources::walk_line("Memory a second after the game's end", &first, &split());
    tick_at(&mut r, &mut env, ms(t0, end + 999));
    assert!(!read_log(&dir, "augur.log").contains("a second after"), "said early");
    tick_until(&mut r, &mut env, t0, end + 1_000, end + 8_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory a second after the game's end").count(), 1, "{augur}");
    assert!(augur.contains(&line), "{augur}");
    assert!(augur.find("Memory after the trim").unwrap() < augur.find(&line).unwrap(), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_that_starts_within_the_second_after_an_end_has_no_walk_after_that_end() {
    let dir = logs_dir("after-end-again");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(split()),
        ..FakeEnv::default()
    };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    let (end, _) = pass_when(&mut r, &mut env, t0, 4_000, |r| r.watcher.game().is_none());
    // A game the Live Client held can end at a live poll and start again at the next session poll, within the
    // second: started here directly, as that session poll would.
    r.game_started(&mut env, ms(t0, end + 500));
    tick_until(&mut r, &mut env, t0, end + 500, end + 3_000);
    assert!(!read_log(&dir, "augur.log").contains("a second after"), "{}", read_log(&dir, "augur.log"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_champion_select_that_ends_without_a_game_says_so_without_memory_figures_too() {
    let dir = logs_dir("champ-alone");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    env.session("Lobby", 2400, 0);
    let (left, _) = pass_when(&mut r, &mut env, t0, 3_000, |r| !r.champ_select);
    tick_until(&mut r, &mut env, t0, left, left + 3_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Champion select ended without a game\n").count(), 1, "{augur}");
    assert!(!augur.contains("Memory after"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_after_each_mayhem_champion_select_ends_memory_is_walked() {
    let dir = logs_dir("champ-walk");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let first = held(97 * MB, 131 * MB);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(first), memory: Some(split()), ..FakeEnv::default() };
    // A dodge: champion select, then the lobby.
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    assert!(r.champ_select, "in a Mayhem champion select");
    env.session("Lobby", 2400, 0);
    let (left, next) = pass_when(&mut r, &mut env, t0, 3_000, |r| !r.champ_select);
    assert_eq!(next, left + 1_000);
    tick_until(&mut r, &mut env, t0, left, left + 8_000);
    // No game followed it: said, and so is its walk.
    let line = crate::resources::walk_line("Memory after a champion select without a game", &first, &split());
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Champion select ended without a game\n").count(), 1, "{augur}");
    assert_eq!(augur.matches("Memory after champion select").count(), 0, "{augur}");
    assert!(augur.contains(&line), "{augur}");
    // Champion select, then the game in the same read (GameStart counts as in game): the start line has the
    // walk with champion select's windows up, and the walk a second later is said in the game's loading.
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, left + 8_000, left + 11_000);
    env.session("GameStart", 2400, 78);
    tick_until(&mut r, &mut env, t0, left + 11_000, left + 20_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Memory after champion select").count(), 1, "{augur}");
    assert_eq!(augur.matches("Champion select ended without a game").count(), 1, "{augur}");
    let started = augur.rfind("Mayhem game started").expect("the game");
    assert!(augur.rfind("Memory after champion select").unwrap() > started, "{augur}");
    assert!(augur.contains(&crate::resources::start_line(&first, None, Some(&split()))), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_ocr_run_is_timed_from_the_game_s_end() {
    let dir = logs_dir("last-ocr");
    let ocr = Runs(std::cell::Cell::new(0));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(split()),
        ..FakeEnv::default()
    };
    // Cards up and unread: the looks run OCR. Then League goes out of view: no looks.
    overlay_game(&mut r, &mut env, true, false);
    let read = last_run(&mut r, &mut env, &ocr, t0, 0, 4_000).expect("OCR ran");
    env.window = None;
    assert_eq!(last_run(&mut r, &mut env, &ocr, t0, 4_000, 18_000), None);
    env.session("EndOfGame", 2400, 77);
    let end = until_over(&mut r, &mut env, t0, 18_000);
    let secs = ((end - read) as f64 / 1000.0).round();
    let augur = read_log(&dir, "augur.log");
    let want = format!("; the last OCR run was {secs} s before the end; read in 3 ms");
    assert!(augur.contains(&want), "{want:?} in {augur}");
    // A game without one.
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, end, end + 4_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, end + 4_000, end + 6_000);
    let augur = read_log(&dir, "augur.log");
    let last = &augur[augur.rfind("Memory after the trim").expect("a second memory line")..];
    assert!(last.contains("; no OCR ran this game; read in 3 ms"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_ocr_run_resets_at_a_game_s_start() {
    let dir = logs_dir("last-ocr-again");
    let ocr = Runs(std::cell::Cell::new(0));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(split()),
        ..FakeEnv::default()
    };
    overlay_game(&mut r, &mut env, true, false);
    assert!(last_run(&mut r, &mut env, &ocr, t0, 0, 4_000).is_some(), "OCR ran");
    // The client and the game lost a moment, and the same game started again, with League out of
    // view since: no OCR ran in it.
    env.window = None;
    let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
    tick_until(&mut r, &mut env, t0, 4_000, 18_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    env.live = live;
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 18_000, 20_000);
    assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 20_000, 22_000);
    let augur = read_log(&dir, "augur.log");
    let last = &augur[augur.rfind("Memory after the trim").expect("a memory line")..];
    assert!(last.contains("; no OCR ran this game; read in 3 ms"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

pub(super) const MADE: Ready =
    Ready::Made { made: Duration::from_millis(60), warm: Warm::Done(Duration::from_millis(25)) };

/// A game from `from` ms: started, a few seconds in, ended, and two seconds after. Returns its end.
fn a_game(r: &mut Runner, env: &mut FakeEnv, t0: Instant, id: i64, from: u64) -> u64 {
    env.session("InProgress", 2400, id);
    tick_until(r, env, t0, from, from + 4_000);
    env.session("EndOfGame", 2400, id);
    tick_until(r, env, t0, from + 4_000, from + 6_000);
    from + 6_000
}

#[test]
fn a_game_s_start_makes_the_ocr_engine_and_its_end_lets_it_go_before_the_heaps_trim() {
    let dir = logs_dir("trim");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 150 * MB)),
        memory: Some(split()),
        trim: Some(Duration::from_millis(6)),
        ..FakeEnv::default()
    };
    // In a game from the first pass.
    overlay_game(&mut r, &mut env, false, false);
    // The start's two reads: before the engine, and with it.
    env.resources_after = [held(97 * MB, 150 * MB), held(99 * MB, 150 * MB)].into_iter().collect();
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (1, 0, true));
    let augur = read_log(&dir, "augur.log");
    let made =
        "OCR engine for this game: made in 60 ms, warmed in 25 ms; 99 MB of private memory with it (+2 MB)";
    assert_eq!(augur.matches(made).count(), 1, "{augur}");
    assert!(augur.find("Memory at the game's start").unwrap() < augur.find(made).unwrap(), "{augur}");
    assert!(this_game(&dir).contains(made), "in this game's lines");
    // The end's reads: before the trims, after the engine went, after the heaps' trim.
    let steps = [held(140 * MB, 150 * MB), held(120 * MB, 150 * MB), held(111 * MB, 150 * MB)];
    env.resources_after = steps.into_iter().collect();
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    assert_eq!((ocr.releases.get(), ocr.made.get(), env.trims), (1, false, 1));
    let trim = crate::resources::Trim {
        before: 140 * MB,
        released: true,
        kept: false,
        after_ocr: Some(120 * MB),
        heaps: Ok(Duration::from_millis(6)),
        after_heaps: Some(111 * MB),
        took: Duration::ZERO,
    };
    let said = trim.line();
    let said = said.strip_suffix("; 0 ms in all").expect("the line ends with its time");
    assert!(said.contains("; 120 MB after the OCR engine was let go; 111 MB after the heaps'"), "{said}");
    let (game, augur) = (this_game(&dir), read_log(&dir, "augur.log"));
    for log in [&game, &augur] {
        assert_eq!(log.matches(said).count(), 1, "{log}");
        let at = |text: &str| log.find(text).unwrap_or_else(|| panic!("{text:?} in {log}"));
        assert!(at(&steps[0].line(None)) < at(said), "{log}");
        assert!(at(said) < at("Memory after the trim: "), "{log}");
    }
    // The next game's start is against the end as the trims left it, and makes a new engine.
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 6_000, 8_000);
    let start = crate::resources::start_line(&held(97 * MB, 150 * MB), Some(&steps[2]), Some(&split()));
    assert!(read_log(&dir, "augur.log").contains(&start), "{start:?}");
    assert_eq!((ocr.readies.get(), ocr.made.get()), (2, true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_end_lets_the_engine_go_then_trims_and_reads_after_each_step_that_ran() {
    let dir = logs_dir("trim-steps");
    let steps = Steps::default();
    let mut ocr = Engine::new(FakeOcr(Some(vec![])), &[MADE, Ready::Failed], MADE);
    ocr.steps = Some(steps.clone());
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 150 * MB)),
        steps: Some(steps.clone()),
        ..FakeEnv::default()
    };
    let ends = [held(140 * MB, 150 * MB), held(120 * MB, 150 * MB), held(111 * MB, 150 * MB)];
    // A game's id, what its heaps' trim answers, the calls at its start and at its end, the end's line.
    type Game<'a> = (i64, Option<Duration>, &'a [&'a str], &'a [&'a str], &'a str);
    let games: [Game; 3] = [
        (
            77,
            Some(Duration::from_millis(6)),
            &["resources", "ready", "resources"],
            &["resources", "release", "resources", "trim", "resources"],
            "; 120 MB after the OCR engine was let go; 111 MB after the heaps' caches were trimmed (6 ms)",
        ),
        // None made at the start: nothing to let go, so the heaps' trim has the second read.
        (
            78,
            Some(Duration::from_millis(6)),
            &["resources", "ready"],
            &["resources", "release", "trim", "resources"],
            "; 120 MB after the heaps' caches were trimmed (6 ms)",
        ),
        // The heaps' trim refused: no read after it.
        (
            79,
            None,
            &["resources", "ready", "resources"],
            &["resources", "release", "resources", "trim"],
            "; 120 MB after the OCR engine was let go; trimming the heaps' caches failed: refused",
        ),
    ];
    let last_line = |dir: &std::path::Path, text: &str| {
        let augur = read_log(dir, "augur.log");
        let at = augur.rfind(text).unwrap_or_else(|| panic!("{text:?} in {augur}"));
        augur[at + text.len()..].lines().next().unwrap().to_string()
    };
    let mut at = 0;
    for (id, trim, start, end, said) in games {
        steps.borrow_mut().clear();
        env.session("InProgress", 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 4_000);
        assert_eq!(*steps.borrow(), start, "game {id}'s start");
        env.trim = trim;
        env.resources_after = ends.into_iter().collect();
        steps.borrow_mut().clear();
        env.session("EndOfGame", 2400, id);
        tick_until(&mut r, &mut env, t0, at + 4_000, at + 6_000);
        assert_eq!(*steps.borrow(), end, "game {id}'s end");
        env.resources_after.clear();
        let line = last_line(&dir, "Trim at the game's end: 140 MB of private memory");
        let rest = line.strip_prefix(said).unwrap_or_else(|| panic!("game {id}: {line}"));
        assert!(rest.starts_with("; ") && rest.ends_with(" ms in all"), "game {id}: {line}");
        at += 6_000;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_trim_without_resources_but_the_engine_goes_all_the_same() {
    let dir = logs_dir("trim-none");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), trim: Some(Duration::from_millis(6)), ..FakeEnv::default() };
    a_game(&mut r, &mut env, t0, 77, 0);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get(), env.trims), (1, 1, false, 0));
    let augur = read_log(&dir, "augur.log");
    assert!(augur.contains("Game over.") && !augur.contains("Trim at the game's end"), "{augur}");
    // Without a read the made line has no memory part.
    assert!(augur.contains("OCR engine for this game: made in 60 ms, warmed in 25 ms\n"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_whose_ocr_engine_couldn_t_be_made_reads_no_cards_until_an_engine_is_made() {
    // The fake makes none on a read; the real one tries every `RETRY` (core's
    // `a_read_without_an_engine_makes_one_at_most_once_a_retry`), so here the next game's start does.
    let dir = logs_dir("trim-failed");
    let ocr = Engine::new(three_cards(), &[Ready::Failed], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 150 * MB)),
        trim: Some(Duration::from_millis(6)),
        ..FakeEnv::default()
    };
    overlay_game(&mut r, &mut env, true, false);
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    let augur = read_log(&dir, "augur.log");
    assert!(
        augur.contains("OCR engine for this game: none could be made; a read tries again every 5 s"),
        "{augur}"
    );
    assert!(!this_game(&dir).contains("Cards: "), "no engine, no cards read");
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 6_000, 10_000);
    assert!(this_game(&dir).contains("Cards: "), "game 78 read its cards");
    assert_eq!(ocr.readies.get(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_game_started_again_keeps_its_engine_and_makes_none() {
    let dir = logs_dir("trim-again");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(held(97 * MB, 150 * MB)), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    // The session lost for three reads, then back with the same id: the watcher ends the game and
    // starts it again (one game). Its engine is kept through it: nothing made or warmed.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (1, 0, true), "kept at the end");
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (2, 0, true), "the same engine");
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Mayhem game started").count(), 2, "{augur}");
    assert_eq!(augur.matches("OCR engine for this game: made").count(), 1, "{augur}");
    assert_eq!(
        augur.matches("OCR engine for this game: the one kept when its session was lost").count(),
        1,
        "{augur}"
    );
    assert!(augur.contains("; the OCR engine kept, as the same game may start again; "), "{augur}");
    assert_eq!(r.games(), 1, "game 77 again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_game_after_a_lost_session_lets_the_kept_engine_go_first_and_makes_its_own() {
    let dir = logs_dir("trim-lost-other");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(held(97 * MB, 150 * MB)), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    env.lcu.remove(SESSION);
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    assert_eq!((ocr.releases.get(), ocr.made.get()), (0, true), "kept at the lost session's end");
    // Another game before the idle mark: the kept engine goes first, and this game makes its own.
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    assert_eq!((ocr.readies.get(), ocr.releases.get(), ocr.made.get()), (2, 1, true));
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("OCR engine for this game: made").count(), 2, "{augur}");
    assert_eq!(augur.matches("; the engine kept from the last game was let go first").count(), 1, "{augur}");
    assert_eq!(r.games(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_ended_with_the_client_closed_lets_its_engine_go() {
    // "Close client during game": the game answers once, then the client's lockfile and process
    // and the game's own answers all go in one pass (as the soak's
    // `a_closed_client_leaves_the_game_to_the_live_client` drives it). The end lets the engine go
    // as for any end, with no "kept" in the trim line.
    let dir = logs_dir("trim-client-closed");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(held(97 * MB, 150 * MB)), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert_eq!((ocr.releases.get(), ocr.made.get()), (0, true), "the game holds its engine");
    // The game answers once, then the client process, its lockfile and the game's answers go together.
    env.level(3);
    tick_until(&mut r, &mut env, t0, 2_000, 4_000);
    (env.lock, env.live) = (None, None);
    env.lcu.clear();
    tick_until(&mut r, &mut env, t0, 4_000, 30_000);
    let augur = read_log(&dir, "augur.log");
    assert!(augur.contains("Trim at the game's end: "), "the game ended\n{augur}");
    assert_eq!((ocr.releases.get(), ocr.made.get()), (1, false), "{augur}");
    assert!(!augur.contains("the OCR engine kept"), "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_session_after_a_start_without_an_engine_keeps_none() {
    // The start couldn't make an engine (and no read made one): its lost session's end has
    // nothing to keep, so the trim says no "kept" and the engine step goes as today.
    let dir = logs_dir("trim-lost-none");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[Ready::Failed], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(held(97 * MB, 150 * MB)), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert!(!ocr.made.get(), "the start made none");
    env.lcu.remove(SESSION);
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    let augur = read_log(&dir, "augur.log");
    assert!(augur.contains("Trim at the game's end: "), "{augur}");
    assert!(!augur.contains("the OCR engine kept"), "{augur}");
    assert_eq!(ocr.releases.get(), 1, "{augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_session_s_end_without_resources_keeps_its_engine() {
    // The system can't say what is held at the end: nothing is measured, and the engine is still
    // kept for the same game.
    let dir = logs_dir("trim-lost-blind");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), resources: None, ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    assert!(ocr.made.get(), "the start made its engine");
    env.lcu.remove(SESSION);
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    assert!(!read_log(&dir, "augur.log").contains("Trim at the game's end: "), "no resources, no trim");
    assert_eq!((ocr.releases.get(), ocr.made.get()), (0, true), "kept at the end");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "a timing: run with --ignored --nocapture"]
fn the_same_game_started_again_spends_no_warm_up_time() {
    let dir = logs_dir("trim-again-timing");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    ocr.warm_for.set(Duration::from_millis(300));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env =
        FakeEnv { lock: Some(lock()), resources: Some(held(97 * MB, 150 * MB)), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    env.lcu.insert(SESSION.into(), session);
    let started = Instant::now();
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    let took = started.elapsed();
    eprintln!("the same game started again: its passes took {} ms", took.as_millis());
    assert!(took < Duration::from_millis(50), "{took:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_engine_is_made_before_the_game_s_first_read() {
    let dir = logs_dir("trim-first-read");
    let ocr = Engine::new(three_cards(), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // In a game with the cards up from the first pass: that pass both starts the game and looks.
    overlay_game(&mut r, &mut env, true, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    assert!(this_game(&dir).contains("Cards: "), "the cards were read");
    assert_eq!(ocr.reads_without.get(), 0, "no read before the engine was made");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_game_s_end_trims_once() {
    let dir = logs_dir("trim-once");
    let ocr = Engine::new(FakeOcr(Some(vec![])), &[], MADE);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 150 * MB)),
        trim: Some(Duration::from_millis(6)),
        ..FakeEnv::default()
    };
    let end = a_game(&mut r, &mut env, t0, 77, 0);
    env.lock = None;
    env.lcu.clear();
    tick_until(&mut r, &mut env, t0, end, end + 12_000);
    env.lock = Some(lock());
    tick_until(&mut r, &mut env, t0, end + 12_000, end + 14_000);
    a_game(&mut r, &mut env, t0, 78, end + 14_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Trim at the game's end").count(), 2, "{augur}");
    assert_eq!((ocr.readies.get(), ocr.releases.get(), env.trims), (2, 2, 2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_s_end_lets_go_of_the_frame_and_the_capture() {
    let dir = logs_dir("release-capture");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 6_000);
    assert!(r.frame.capacity() > 0, "the game's looks keep a frame");
    // A look whose capture fails gives the frame back too.
    env.screen = None;
    tick_until(&mut r, &mut env, t0, 6_000, 7_000);
    assert!(env.asked.iter().filter(|a| *a == "capture").count() >= 2);
    assert!(r.frame.capacity() > 0, "a failed look keeps the frame");
    assert_eq!(env.released, 0);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 7_000, 9_000);
    assert_eq!((r.frame.capacity(), env.released), (0, 1), "let go once, at the end");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In game 77 with Symphony of War picked at level 3, the client closes and then the game goes quiet: it ends.
/// Returns the time it ended by, and the Live Client answer taken away.
fn lost_after_a_pick(
    r: &mut Runner,
    env: &mut FakeEnv,
    ocr: &Script,
    t0: Instant,
) -> (u64, Option<(u16, String)>) {
    let picked = pick_symphony(r, env, ocr, t0, 3, &[]);
    assert_eq!((r.game.tracker.picks(), r.regular_picks()), (&[Pick::Known(3)][..], 1), "level 3's pick");
    env.lock = None;
    env.lcu.remove(SESSION);
    let live = env.live.take();
    tick_until(r, env, t0, picked, picked + 20_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    (picked + 20_000, live)
}

/// The client back at `at`, in `phase` of game `id`, and the game answering again.
fn back(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    at: u64,
    live: Option<(u16, String)>,
    phase: &str,
    id: i64,
) -> u64 {
    env.lock = Some(lock());
    env.session(phase, 2400, id);
    env.live = live;
    tick_until(r, env, t0, at, at + 10_000);
    at + 10_000
}

const CARRY: &str = "The same game started again; its picks so far carry on: Symphony of War";

#[test]
fn a_reconnect_after_the_client_closed_keeps_the_game_s_picks() {
    // "Close client during game" on, and the game lost: the client reconnects to the same game, which starts
    // again with the picks it had.
    let dir = logs_dir("reconnect-picks");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let (lost, live) = lost_after_a_pick(&mut r, &mut env, &ocr, t0);
    assert!(r.game.counts.is_empty(), "reset at the end");
    let at = back(&mut r, &mut env, t0, lost, live, "Reconnect", 77);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3)], "{log}");
    assert_eq!(r.regular_picks(), 1, "{log}");
    assert_eq!(log.matches(CARRY).count(), 1, "{log}");
    assert!(!log.contains("A new game started before"), "{log}");
    // The next pick, from cards that aren't the first's, then the game's end: the check has both.
    let closed = pick_blade_waltz(&mut r, &mut env, &ocr, t0, at);
    assert_eq!(r.game.tracker.known(), vec![3, 4], "{}", read_log(&dir, "augur.log"));
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, closed, closed + 3_000);
    let check = r.history.as_ref().map(|h| (h.game_id, h.picks.clone()));
    assert_eq!(check, Some((77, vec![Pick::Known(3), Pick::Known(4)])));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_game_after_a_lost_session_starts_with_no_picks() {
    let dir = logs_dir("reconnect-other");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let (lost, live) = lost_after_a_pick(&mut r, &mut env, &ocr, t0);
    back(&mut r, &mut env, t0, lost, live, "InProgress", 78);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
    assert_eq!(r.game.tracker.picks(), &[], "{log}");
    assert_eq!(r.regular_picks(), 0);
    assert!(!log.contains(CARRY), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cards_hidden_at_the_loss_come_back_as_the_same_screen() {
    // Cards up and hidden (no click) when the game is lost: its end closes them as an unknown pick. Back in the
    // same game, the same cards are that screen again: the close wasn't a pick.
    let dir = logs_dir("reconnect-hidden");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    let next = vec![line("Blade Waltz", 0.26), line("Sneakerhead", 0.5)];
    *ocr.0.borrow_mut() = next.clone();
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, picked, picked + 1_000);
    assert!(r.game.tracker.cards_up());
    let gone = close_cards(&mut r, &mut env, t0, picked + 1_000);
    assert!(r.game.tracker.hidden(), "{}", read_log(&dir, "augur.log"));
    env.lock = None;
    env.lcu.remove(SESSION);
    let live = env.live.take();
    tick_until(&mut r, &mut env, t0, gone, gone + 20_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    let at = back(&mut r, &mut env, t0, gone + 20_000, live, "Reconnect", 77);
    assert_eq!(
        r.game.tracker.picks(),
        &[Pick::Known(3), Pick::Unknown],
        "the hidden cards closed at the end"
    );
    // The cards back at a death: the level-3 pick carried, nothing is owed, so a death is when the reader looks.
    *ocr.0.borrow_mut() = next;
    answer_dead(&mut env, true);
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, at, at + 3_500);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("The same cards are back: that close wasn't a pick"), "{log}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3)], "{log}");
    assert_eq!(r.game.counts.len(), 1, "counted as the picks are");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_carry_outlives_a_match_history_check_that_gave_up() {
    // The client away for longer than the check's tries: the same game back still has its picks.
    let dir = logs_dir("reconnect-late");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let (lost, live) = lost_after_a_pick(&mut r, &mut env, &ocr, t0);
    tick_until(&mut r, &mut env, t0, lost, lost + 200_000);
    assert!(r.history.is_none(), "the check gave up");
    back(&mut r, &mut env, t0, lost + 200_000, live, "Reconnect", 77);
    let log = read_log(&dir, "augur.log");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3)], "{log}");
    assert_eq!(log.matches(CARRY).count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reconnect_keeps_how_each_pick_counted() {
    // Level 3's pick, then an event's, which never counts for a level. The screen carried is the event's: counted
    // again from it, both picks would be the event's.
    let dir = logs_dir("reconnect-counts");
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
    *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("POWER", 0.74)];
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_until(&mut r, &mut env, t0, first + 1_000, first + 2_000);
    assert!(r.game.tracker.cards_up(), "{}", read_log(&dir, "augur.log"));
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    tick_until(&mut r, &mut env, t0, first + 2_000, first + 2_200);
    let gone = close_cards(&mut r, &mut env, t0, first + 2_200);
    ocr.0.borrow_mut().clear();
    tick_until(&mut r, &mut env, t0, gone, gone + 1_000);
    assert_eq!(r.game.tracker.known(), vec![3, EVENT_CARDS[0]]);
    let levels = |r: &Runner| r.game.counts.iter().map(|c| *c == Counts::Level).collect::<Vec<_>>();
    assert_eq!(levels(&r), [true, false], "the event's pick isn't a level's");
    env.lock = None;
    env.lcu.remove(SESSION);
    let live = env.live.take();
    tick_until(&mut r, &mut env, t0, gone + 1_000, gone + 21_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    back(&mut r, &mut env, t0, gone + 21_000, live, "Reconnect", 77);
    assert_eq!(levels(&r), [true, false], "{}", read_log(&dir, "augur.log"));
    assert_eq!(r.regular_picks(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_after_the_end_the_holders_line_follows_the_walk_but_not_after_champion_select() {
    let dir = logs_dir("memory-holders");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(split()),
        holders: Some(crate::holders::Holders::default()),
        ..FakeEnv::default()
    };
    // A dodge first: its walk has no holders line.
    env.session("ChampSelect", 2400, 0);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    env.session("Lobby", 2400, 0);
    let (left, _) = pass_when(&mut r, &mut env, t0, 3_000, |r| !r.champ_select);
    tick_until(&mut r, &mut env, t0, left, left + 3_000);
    assert!(read_log(&dir, "augur.log").contains("Memory after a champion select without a game: "));
    assert_eq!(env.holders_asked, 0, "no scan after champion select");
    // A game and its end.
    let at = left + 3_000;
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, at, at + 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, at + 4_000, at + 8_000);
    let augur = read_log(&dir, "augur.log");
    let walk = augur.find("Memory a second after the game's end").expect("walk");
    let holders = augur.find("Memory holders (a second after game 1's end): ").expect("holders");
    assert!(walk < holders, "{augur}");
    assert_eq!(env.holders_asked, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dlls_from_outside_windows_are_said_at_startup_and_new_ones_at_the_first_game() {
    let dir = logs_dir("outside-dlls");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let ms = Duration::from_millis(2);
    let mut env = FakeEnv {
        lock: Some(lock()),
        outside: Some((vec!["nvoglv64.dll".into()], ms)),
        ..FakeEnv::default()
    };
    r.say_outside(&mut env);
    env.outside = Some((vec!["nvoglv64.dll".into(), "RTSSHooks64.dll".into()], ms));
    overlay_game(&mut r, &mut env, false, false);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 6_000);
    env.outside = Some((vec!["late.dll".into()], ms));
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 6_000, 10_000);
    let augur = read_log(&dir, "augur.log");
    assert!(augur.contains("DLLs from outside Windows: nvoglv64.dll; listed in 2 ms\n"), "{augur}");
    assert!(
        augur.contains("DLLs from outside Windows, new since startup: RTSSHooks64.dll; listed in 2 ms\n"),
        "{augur}"
    );
    assert!(!augur.contains("late.dll"), "only the first game looks again: {augur}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_allocation_that_grew_by_a_game_s_start_is_what_the_scan_after_its_end_looks_into() {
    use crate::holders::{Holders, Span};
    use crate::walk::Allocation;
    let dir = logs_dir("memory-target");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let reading = |grower: u64| Memory {
        found: vec![
            Allocation { base: 0x10, committed: 30 * MB, reserved: 32 * MB, heap: None },
            Allocation { base: 0x20, committed: grower * MB, reserved: 64 * MB, heap: None },
        ],
        ..split()
    };
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(reading(5)),
        holders: Some(Holders::default()),
        ..FakeEnv::default()
    };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 4_000);
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, 4_000, 8_000);
    assert_eq!(env.spans, vec![None], "game 1's end: nothing to compare with yet");
    // Game 2 starts with 0x20 grown by 4 MB.
    env.memory = Some(reading(9));
    env.session("InProgress", 2400, 78);
    tick_until(&mut r, &mut env, t0, 8_000, 12_000);
    env.session("EndOfGame", 2400, 78);
    tick_until(&mut r, &mut env, t0, 12_000, 16_000);
    assert_eq!(env.spans, vec![None, Some(Span { base: 0x20, len: 64 * MB })]);
    let augur = read_log(&dir, "augur.log");
    assert!(
        augur.contains(
            "Memory holders (a second after game 2's end): the allocation that grew most by game 2's start, 9 of 64 MB (+4 MB since game 1's start; there since game 1's start), is pointed at from no DLL;"
        ),
        "{augur}"
    );
    let after =
        augur.lines().rfind(|l| l.contains("Memory a second after the game's end: ")).expect("a walk");
    assert!(
        after.contains(
            "the largest allocations 30 of 32 MB (since game 1's start) and 9 of 64 MB (since game 1's start)"
        ),
        "{after}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_started_again_names_what_came_with_it_as_its_start_again() {
    use crate::walk::Allocation;
    let dir = logs_dir("memory-start-again");
    let ocr = FakeOcr(Some(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let a = |base: usize, committed: u64| Allocation {
        base,
        committed: committed * MB,
        reserved: 64 * MB,
        heap: None,
    };
    let mut env = FakeEnv {
        lock: Some(lock()),
        resources: Some(held(97 * MB, 131 * MB)),
        memory: Some(Memory { found: vec![a(0x10, 30)], ..split() }),
        ..FakeEnv::default()
    };
    env.session("InProgress", 2400, 77);
    tick_until(&mut r, &mut env, t0, 0, 2_000);
    // The session lost for a moment, then back with the same id, and a new allocation up.
    let session = env.lcu.remove(SESSION).unwrap();
    tick_until(&mut r, &mut env, t0, 2_000, 9_000);
    env.memory = Some(Memory { found: vec![a(0x10, 30), a(0x30, 9)], ..split() });
    env.lcu.insert(SESSION.into(), session);
    tick_until(&mut r, &mut env, t0, 9_000, 11_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Mayhem game started").count(), 2, "started again");
    let again =
        augur.lines().filter(|l| l.contains("Memory at the game's start: ")).nth(1).expect("its start line");
    assert!(again.contains("9 of 64 MB (since game 1's start again)"), "{again}");
    let _ = std::fs::remove_dir_all(&dir);
}
