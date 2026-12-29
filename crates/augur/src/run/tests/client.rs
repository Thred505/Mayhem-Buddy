use super::*;

#[test]
fn follows_the_client_from_closed_to_lobby_and_back() {
    let dir = logs_dir("stages");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    assert_eq!(r.tick(&mut env, t0), ms(t0, 5000), "no client: look again in 5 s");
    assert_eq!(r.status(), Status::WaitingForLeague);
    assert_eq!(r.tick(&mut env, ms(t0, 1000)), ms(t0, 5000), "nothing is due before then");
    env.lock = Some(lock());
    env.lcu.insert(SESSION.into(), (404, r#"{"message":"No gameflow session"}"#.into()));
    env.lcu.insert(GAME_VERSION.into(), (200, r#""16.23.734.6363""#.into()));
    assert_eq!(r.tick(&mut env, ms(t0, 5000)), ms(t0, 7000), "the session every 2 s");
    assert_eq!(r.status(), Status::LeagueOpen);
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 7000));
    assert_eq!(r.status(), Status::InLobby);
    env.lock = None;
    env.lcu.clear();
    r.tick(&mut env, ms(t0, 9000));
    assert_eq!(r.status(), Status::WaitingForLeague);
    let log = read_log(&dir, "augur.log");
    for line in [
        "Status: Waiting for League",
        "League client found (port 52314)",
        "Data from 16.22; the game is on 16.23.734.6363",
        "Status: League open",
        "Status: In lobby",
        "League client closed",
    ] {
        assert!(log.contains(line), "{line:?} in\n{log}");
    }
    assert!(!log.contains("pw"), "the password is never logged");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_view_names_your_champion_and_the_data() {
    let dir = logs_dir("view");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let v = r.view();
    assert_eq!((v.status, v.champion, v.data.as_str()), (Status::WaitingForLeague, None, "Patch 16.22"));
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.session("InProgress", 2400, 77);
    env.level(3);
    r.tick(&mut env, t0);
    let v = r.view();
    assert_eq!(v.status, Status::InGame);
    assert_eq!(v.champion.as_deref(), Some("Annie"));
    assert_eq!(v.data, "Patch 16.22 · 1 play style");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_update_s_pack_swaps_in_on_its_own() {
    let dir = logs_dir("update-pack");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    let mut newer = pack();
    (newer.patch, newer.aramhex_seq) = ("16.23".into(), 19);
    r.take(FromUpdate::Pack(newer, Outcome::Updated));
    assert_eq!(r.view().data, "Patch 16.23 · 1 play style");
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Data: patch 16.23 (AramHex #19); refresh: Updated"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refresh_that_failed_is_one_line_and_the_data_stays() {
    // As when AramHex's newest seq has no rank bands: the startup refresh hands back the old pack.
    let dir = logs_dir("update-failed");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    let why = "AramHex #26 (16.24) has no rank bands yet; keeping patch 16.22 data";
    r.take(FromUpdate::Pack(pack(), Outcome::Failed(why.into())));
    assert_eq!(r.view().data, "Patch 16.22 · 1 play style");
    let log = read_log(&dir, "augur.log");
    let line = format!("Data: patch 16.22 (AramHex #{}); refresh: Failed({why:?})", pack().aramhex_seq);
    assert_eq!(log.matches(&line).count(), 1, "{log}");
    assert_eq!(log.matches("refresh: Failed").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn augur_log_says_when_the_refresh_kept_the_old_spell_pairs() {
    let dir = logs_dir("kept-pairs");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    let why = "updated, but AramHex seq 25 has spell pairs for 80 listed champions, down from 170; keeping the old pairs";
    r.take(FromUpdate::Pack(pack(), Outcome::Failed(why.into())));
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("keeping the old pairs"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_rest_of_the_update_swaps_the_play_styles_and_the_card_reasons() {
    let dir = logs_dir("update-rest");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    let mut newer = styles();
    newer.version = 4;
    // A newer list with one more style: the count follows it.
    let mut more = newer.styles[0].clone();
    more.id = "punch-loop-two".into();
    newer.styles.push(more);
    let refreshed = Refreshed { styles: newer, icons: None, outcome: Outcome::Updated, warnings: vec![] };
    let reasons = crate::built_in_reasons();
    let v = reasons.version;
    r.take(FromUpdate::Rest(Updated {
        styles: refreshed,
        reasons,
        reasons_outcome: Outcome::Updated,
        reasons_note: Some(
            "reasons: dropped a line that is blank, and the 1 of 9 entries that show it".into(),
        ),
        offline: false,
        timed_out: false,
    }));
    assert_eq!(r.view().data, "Patch 16.22 · 2 play styles");
    assert_eq!(r.reasons.version, v);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Play styles: v4 (2 styles); refresh: Updated"), "{log}");
    let line = format!(
        "Card reasons: v{v}; refresh: Updated (reasons: dropped a line that is blank, and the 1 of 9 entries that show it)"
    );
    assert!(log.contains(&line), "{log}");
    assert!(!log.contains("Data: patch"), "the pack came on its own: {log}");
    assert!(!log.contains("Startup update: stopped"), "an update in time says nothing: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_the_startup_update_s_list_one_copy_is_kept_and_a_later_pack_fits_it_again() {
    let dir = logs_dir("styles-one-copy");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    assert!(r.styles_all.is_some(), "whole while a pack may still come");
    r.take(FromUpdate::Pack(pack(), Outcome::Updated));
    let refreshed = Refreshed { styles: styles(), icons: None, outcome: Outcome::Updated, warnings: vec![] };
    r.take(FromUpdate::Rest(Updated {
        styles: refreshed,
        reasons: crate::built_in_reasons(),
        reasons_outcome: Outcome::Updated,
        reasons_note: None,
        offline: false,
        timed_out: false,
    }));
    assert!(r.styles_all.is_none(), "the update's list was its last message: one copy");
    assert_eq!(r.styles.as_ref().map(|s| s.styles.len()), Some(1));
    assert!(r.view().data.ends_with("1 play style"), "{}", r.view().data);
    // A pack after it (none comes from the update) fits the fitted list again: Punch loop needs
    // augment 1.
    let mut without = pack();
    without.augments.retain(|a| a.id != 1);
    r.swap_pack(without, "Updated");
    assert_eq!(r.styles.as_ref().map(|s| s.styles.len()), Some(0));
    assert!(r.view().data.ends_with("1 play style"), "the list's own count: {}", r.view().data);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dropped_line_and_the_bench_switch_are_said_on_the_card_reasons_line() {
    // The update's card reasons dropped a line and turn the bench labels off: one line says both.
    let dir = logs_dir("update-dropped-and-off");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    let refreshed =
        Refreshed { styles: styles(), icons: None, outcome: Outcome::Unchanged, warnings: vec![] };
    let reasons = Reasons { bench_labels: Some(false), ..crate::built_in_reasons() };
    let v = reasons.version;
    let dropped = "reasons: dropped a line that is blank, and the 2 of 10 entries that show it";
    r.take(FromUpdate::Rest(Updated {
        styles: refreshed,
        reasons,
        reasons_outcome: Outcome::Updated,
        reasons_note: Some(dropped.into()),
        offline: false,
        timed_out: false,
    }));
    let log = read_log(&dir, "augur.log");
    let line = format!("Card reasons: v{v}; refresh: Updated ({dropped}); bench labels turned off\n");
    assert!(log.contains(&line), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_update_that_ran_out_of_time_says_so_once() {
    let dir = logs_dir("update-late");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(styles(), "built in", &[]);
    let late = Outcome::Failed("GH/icons.bin: not asked, past the time limit".into());
    let refreshed = Refreshed { styles: styles(), icons: None, outcome: late, warnings: vec![] };
    r.take(FromUpdate::Rest(Updated {
        styles: refreshed,
        reasons: crate::built_in_reasons(),
        reasons_outcome: Outcome::Unchanged,
        reasons_note: None,
        offline: false,
        timed_out: true,
    }));
    let log = read_log(&dir, "augur.log");
    let line = "Startup update: stopped after 60 s; what hadn't arrived stays as it was";
    assert_eq!(log.matches(line).count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn another_mode_is_not_followed() {
    let dir = logs_dir("aram");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 450, 5);
    env.level(3);
    for s in 0..5 {
        r.tick(&mut env, ms(t0, s * 2000));
    }
    assert!(!env.asked.iter().any(|a| a == LIVE_DATA), "{:?}", env.asked);
    assert_eq!(r.status(), Status::LeagueOpen);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn says_when_league_is_in_fullscreen() {
    let dir = logs_dir("fullscreen");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    env.session("InProgress", 2400, 77);
    r.tick(&mut env, t0);
    assert_eq!(r.status(), Status::SetBorderless);
    assert!(read_log(&dir, "augur.log").contains("Status: Set League to Borderless"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fullscreen_chosen_mid_game_hides_the_overlay_and_says_so() {
    let dir = logs_dir("fullscreen-mid-game");
    let ocr = three_cards();
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    overlay_game(&mut r, &mut env, false, true);
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    r.tick(&mut env, t0);
    assert!(r.overlay().combo.is_some());
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    r.tick(&mut env, ms(t0, 8000));
    assert!(r.overlay().combo.is_some(), "read again 10 s after the start");
    r.tick(&mut env, ms(t0, 10_000));
    assert_eq!(r.status(), Status::SetBorderless);
    assert_eq!(r.overlay(), Overlay::default());
    assert_eq!(env.asked.iter().filter(|a| *a == GAME_SETTINGS).count(), 2);
    let game = this_game(&dir);
    let line = "League is in Fullscreen now. Set it to Borderless (Settings > Video > Window Mode) so Augur can read the cards";
    assert_eq!(game.matches(line).count(), 1, "{game}");
    r.tick(&mut env, ms(t0, 20_000));
    assert_eq!(this_game(&dir).matches(line).count(), 1, "said once");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_fake_env_gives_the_client_window_it_was_given() {
    let mut env = FakeEnv::default();
    assert_eq!(env.client_window(), None);
    let win = ClientWindow {
        rect: Rect { x: 100, y: 50, w: 1280, h: 720 },
        area: Rect { x: 100, y: 50, w: 1280, h: 720 },
        work: Rect { x: 0, y: 0, w: 1920, h: 1040 },
        scale: 1.5,
        minimized: false,
        foreground: true,
    };
    env.client = Some(win);
    assert_eq!(env.client_window(), Some(win));
}

#[test]
fn lines_from_the_window_thread_go_to_augur_log_once() {
    let dir = logs_dir("window-lines");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send("The overlay window couldn't be created".to_string()).unwrap();
    tx.send("The overlay couldn't be placed over League".to_string()).unwrap();
    r.say_sent(&rx);
    r.say_sent(&rx);
    // The window closed first: nothing more, and no fuss.
    drop(tx);
    r.say_sent(&rx);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("The overlay window couldn't be created").count(), 1, "{log}");
    assert_eq!(log.matches("The overlay couldn't be placed over League").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_line_names_the_logs_folder_without_the_account_s_folder() {
    let line = following_line(&crate::paths::logs_dir());
    let account = std::env::var("LOCALAPPDATA").or_else(|_| std::env::var("HOME")).unwrap();
    assert!(line.starts_with(&format!("Augur {}: following League. Logs go to ", env!("CARGO_PKG_VERSION"))));
    assert!(line.ends_with("logs.") && !line.contains(&account), "{line}");
}

#[test]
fn where_startup_data_came_from_reads_plainly() {
    assert_eq!(loaded_from(true, None), "cached");
    let dropped = "reasons: dropped a line that is blank".to_string();
    assert_eq!(loaded_from(true, Some(dropped)), "cached (reasons: dropped a line that is blank)");
    assert_eq!(loaded_from(false, None), "built in");
    let why = "cached styles.json refused: styles: schema 2".to_string();
    assert_eq!(loaded_from(false, Some(why)), "built in (cached styles.json refused: styles: schema 2)");
}

#[test]
fn a_refused_cache_s_note_is_cut_to_200_characters() {
    // serde quotes the value it refused: a hand-edited cache can make that megabytes.
    let long =
        format!("cached pack.json refused: data pack: invalid type: string \"{}\"", "x".repeat(4 << 20));
    let line = loaded_from(false, Some(long.clone()));
    let kept: String = long.chars().take(200).collect();
    // A cut that breaks says the line's length, not its megabytes: the test's output is public.
    assert!(line.len() < 1024, "the line is {} bytes", line.len());
    assert_eq!(line, format!("built in ({kept}…)"));
    // Exactly 200 characters, multi-byte ones too, stay whole.
    let euros = "€".repeat(200);
    assert_eq!(loaded_from(false, Some(euros.clone())), format!("built in ({euros})"));
    let more = "€".repeat(201);
    assert_eq!(loaded_from(false, Some(more)), format!("built in ({euros}…)"));
}

#[test]
fn names_under_more_than_one_id_are_said_once_and_again_when_they_change() {
    let dir = logs_dir("shared-names");
    let ocr = FakeOcr(None);
    // Mystic Punch (S for Annie) and Sneakerhead (B) under one name: their grades differ.
    let mut shared = pack();
    shared.augments[1].name = shared.augments[0].name.clone();
    let mut r = Runner::new(&ocr, shared.clone(), &dir, Instant::now());
    r.say_loaded(&Loaded::default(), 3);
    let head = "Card reading: names under more than one id: ";
    assert_eq!(read_log(&dir, "augur.log").matches(head).count(), 1, "said at startup");
    // The startup update swaps the same pack in again: no second line.
    r.swap_pack(shared.clone(), "Unchanged");
    // Five more, each one augment listed twice (no grades to tell them apart), all sorting before
    // Mystic Punch: the one whose grades differ is named first, four more, and one counted.
    let mut six = shared.clone();
    for (n, name) in ["Alpha", "Bravo", "Delta", "Echo", "Hotel"].iter().enumerate() {
        for k in 0..2 {
            let id = 100 + 2 * n as i64 + k;
            six.augments.push(Augment {
                id,
                name: format!("{name} Twin"),
                rarity: Rarity::Gold,
                tags: vec![],
            });
        }
    }
    r.swap_pack(six, "Updated");
    r.swap_pack(pack(), "Updated");
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches(head).count(), 2, "{log}");
    assert!(
        log.contains(&format!("{head}Mystic Punch (ids 1, 2: grades differ, read as 1); Alpha Twin")),
        "{log}"
    );
    assert!(log.contains("Alpha Twin (ids 100, 101: same grades, read as 100)"), "{log}");
    assert!(log.contains("Echo Twin (ids 106, 107: same grades, read as 106) and 1 more\n"), "{log}");
    assert!(!log.contains("Hotel Twin"), "the sixth is counted, not named: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn augur_log_says_where_each_piece_of_startup_data_came_from() {
    let dir = logs_dir("loaded");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    let loaded = Loaded {
        pack: "cached".into(),
        styles: "built in (cached styles.json refused: styles: schema 2)".into(),
        style_warnings: vec![],
        reasons: "built in".into(),
        icons: "built in (cached icons.bin is v7, the list is v6)".into(),
    };
    r.say_loaded(&loaded, 6);
    r.swap_styles(styles(), &loaded.styles, &loaded.style_warnings);
    r.swap_reasons(Reasons::default(), &loaded.reasons);
    let log = read_log(&dir, "augur.log");
    let p = pack();
    assert!(log.contains(&format!("Data: patch {} (AramHex #{}); cached", p.patch, p.aramhex_seq)), "{log}");
    assert!(log.contains("Item icons: v6; built in (cached icons.bin is v7, the list is v6)"), "{log}");
    assert!(log.contains("styles); built in (cached styles.json refused: styles: schema 2)"), "{log}");
    assert!(log.contains("Card reasons: v0; built in"), "{log}");
    assert!(!log.contains("built in or cached"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fit_warnings_are_said_once_until_they_change() {
    let dir = logs_dir("fit-once");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    // `styles()`'s one style, punch-loop, has core [1] and support [2]. A pack without augment 2
    // (Sneakerhead) keeps the style and gives one fit warning.
    let mut lean = pack();
    lean.augments.retain(|a| a.id != 2);
    let mut r = Runner::new(&ocr, lean.clone(), &dir, t0);
    let said = |dir: &Path| read_log(dir, "augur.log").matches("aren't in this patch's Mayhem list").count();
    r.swap_styles(styles(), "built in", &[]);
    assert_eq!(said(&dir), 1);
    // The refresh's pack, then its list: the same warning, not said again.
    r.swap_pack(lean, "Updated");
    r.swap_styles(styles(), "refresh: Unchanged", &[]);
    assert_eq!(said(&dir), 1);
    // A pack that has every augment: no warning. Then the lean one again: said again.
    r.swap_pack(pack(), "Updated");
    let mut lean = pack();
    lean.augments.retain(|a| a.id != 2);
    r.swap_pack(lean, "Updated");
    assert_eq!(said(&dir), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_cached_list_s_many_warnings_are_said_as_twenty_lines_and_a_count() {
    // `styles()` as a newer cache, with 25 entries that don't parse ahead of its one style.
    let data = logs_dir("many-warnings-data");
    std::fs::create_dir_all(&data).unwrap();
    let head = styles().to_json().replace("\"version\": 3", "\"version\": 4");
    let at = head.find("\"styles\": [").unwrap() + "\"styles\": [".len();
    let json = format!("{}{}{}", &head[..at], "{},".repeat(25), &head[at..]);
    std::fs::write(data.join(augur_core::styles::STYLES_FILE), json).unwrap();
    let (list, note, warnings) = augur_core::styles::load_noted(&data, &styles());
    assert_eq!((list.version, note), (4, None));
    let dir = logs_dir("many-warnings");
    let ocr = FakeOcr(None);
    let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
    r.swap_styles(list, "cached", &warnings);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Play styles: style #").count(), 20, "{log}");
    assert!(log.contains("Play styles: style #20: missing field `id`, dropped\n"), "{log}");
    assert!(log.contains("Play styles: 5 more warnings\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn says_once_a_game_that_league_took_too_long_to_answer() {
    let dir = logs_dir("deadline");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    let line = "The game's data took over 0.75 s to answer; Augur keeps trying";
    let said =
        |dir: &Path| (this_game(dir).matches(line).count(), read_log(dir, "augur.log").matches(line).count());
    // No game id, so neither game waits for a pick check after its end.
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, t0);
    // The Live Client refuses at first: that's no slow answer.
    assert_eq!(said(&dir), (0, 0));
    // Then it runs out its deadline at every poll, and so does the window mode read at 10 s.
    env.timed_out = vec![LIVE_DATA.into(), GAME_SETTINGS.into()];
    for s in 1..=5 {
        r.tick(&mut env, ms(t0, s * 2000));
    }
    assert_eq!(env.asked.iter().filter(|a| *a == GAME_SETTINGS).count(), 2, "{:?}", env.asked);
    assert_eq!(said(&dir), (1, 1), "once a game");
    env.timed_out.clear();
    env.session("EndOfGame", 2400, 0);
    r.tick(&mut env, ms(t0, 12_000));
    // The next game: the client's session read runs out its deadline once.
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, ms(t0, 14_000));
    env.timed_out = vec![SESSION.into()];
    r.tick(&mut env, ms(t0, 16_000));
    env.timed_out.clear();
    r.tick(&mut env, ms(t0, 18_000));
    assert_eq!(r.status(), Status::InGame);
    assert_eq!(said(&dir), (1, 2), "said again in the next game");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slow_answer_with_no_game_followed_counts_for_no_game_and_is_said_once_a_stretch() {
    let dir = logs_dir("deadline-no-game");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    let in_game = "The game's data took over 0.75 s to answer; Augur keeps trying";
    let no_game = "With no game followed, League took over 0.75 s to answer; Augur keeps trying";
    let count = |line: &str| read_log(&dir, "augur.log").matches(line).count();
    // Game 1 ends with no slow answer. No game id, so neither game waits for a pick check.
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 2_000));
    env.session("EndOfGame", 2400, 0);
    r.tick(&mut env, ms(t0, 4_000));
    assert!(r.watcher.game().is_none());
    let counted = r.game.api.line();
    // The client's session read runs out its deadline twice after the end, as it did 2 s after
    // "Game over" in the v0.7.7 log: said once, and in no game's counts.
    env.timed_out = vec![SESSION.into()];
    r.tick(&mut env, ms(t0, 6_000));
    r.tick(&mut env, ms(t0, 8_000));
    env.timed_out.clear();
    assert_eq!((count(no_game), count(in_game)), (1, 0), "{}", read_log(&dir, "augur.log"));
    assert_eq!(r.game.api.line(), counted, "the finished game's counts stay as its end said them");
    // Game 2: a slow answer in it is its own, and its end counts it.
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, ms(t0, 10_000));
    env.timed_out = vec![SESSION.into()];
    r.tick(&mut env, ms(t0, 12_000));
    env.timed_out.clear();
    env.session("EndOfGame", 2400, 0);
    r.tick(&mut env, ms(t0, 14_000));
    assert_eq!(count(in_game), 1, "{}", read_log(&dir, "augur.log"));
    let log = read_log(&dir, "augur.log");
    let ends: Vec<&str> = log.lines().filter(|l| l.contains("Game data: ")).collect();
    assert_eq!(ends.len(), 2, "{log}");
    assert!(
        ends[0].contains(", 0 timed out at 750 ms,") && ends[1].contains(", 1 timed out at 750 ms,"),
        "{log}"
    );
    // The stretch after game 2's end says it again.
    env.timed_out = vec![SESSION.into()];
    r.tick(&mut env, ms(t0, 16_000));
    assert_eq!(count(no_game), 2, "{}", read_log(&dir, "augur.log"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_game_s_end_counts_its_requests_and_the_ones_that_ran_out_their_deadlines() {
    let dir = logs_dir("deadline-count");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.session("InProgress", 2400, 0);
    r.tick(&mut env, t0);
    let lives = |env: &FakeEnv| env.asked.iter().filter(|a| *a == LIVE_DATA).count();
    let before = lives(&env);
    env.unconnected = vec![LIVE_DATA.into()];
    for s in 1..=2 {
        r.tick(&mut env, ms(t0, s * 2000));
    }
    let unconnected = lives(&env) - before;
    env.unconnected.clear();
    // A connect that runs out isn't the deadline's "took over" line.
    let so_far = this_game(&dir);
    assert!(!so_far.contains("took over"), "{so_far}");
    env.timed_out = vec![LIVE_DATA.into()];
    for s in 3..=5 {
        r.tick(&mut env, ms(t0, s * 2000));
    }
    let timed_out = lives(&env) - before - unconnected;
    env.timed_out.clear();
    env.session("EndOfGame", 2400, 0);
    r.tick(&mut env, ms(t0, 12_000));
    assert!(timed_out >= 1 && unconnected >= 1);
    let game = this_game(&dir);
    let line = game.lines().find_map(|l| l.find("Game data: ").map(|at| &l[at..])).expect(&game);
    // 3 refused: the puuid and version reads (no CURRENT_SUMMONER or GAME_VERSION here) and the first
    // Live read (no Live answer).
    let end =
        format!(", {timed_out} timed out at 750 ms, {unconnected} couldn't connect within 250 ms, 3 refused");
    assert!(line.ends_with(&end), "{line}");
    let requests: usize = line["Game data: ".len()..].split(' ').next().unwrap().parse().unwrap();
    assert!(requests > timed_out + unconnected, "{line}");
    // Only this game's requests: from the session read that started it to the one that ended it.
    let start = env.asked.iter().position(|a| a == SESSION).unwrap() + 1;
    let asked = env.asked[start..].iter().filter(|a| *a != "capture").count();
    assert_eq!(requests, asked, "{line}");
    // The deadline's line, once a game.
    assert_eq!(game.matches("took over 0.75 s").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_that_keeps_failing_is_named_then_its_return() {
    let dir = logs_dir("client-failing");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(SESSION.into(), (503, "{}".into()));
    for s in (0..=12).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 14_000));
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains("League client: couldn't read an answer for 10 s (6 reads): error status 503\n"),
        "{log}"
    );
    assert!(log.contains("League client: answering again after 14 s (7 reads without one)\n"), "{log}");
    // Refused with the lockfile there: the error's words.
    env.lcu.remove(SESSION);
    for s in (16..=28).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains(&format!(
            "League client: couldn't read an answer for 10 s (6 reads): {SESSION}: connection refused\n"
        )),
        "{log}"
    );
    // Restarted on a new port: today's line, the run dropped, so no "answering again" when it reads.
    env.lock = Some(Lockfile { port: 52315, ..lock() });
    r.tick(&mut env, ms(t0, 30_000));
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 32_000));
    // Closed after a run that was said: the same.
    env.lcu.remove(SESSION);
    for s in (34..=46).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    env.lock = None;
    r.tick(&mut env, ms(t0, 48_000));
    env.lock = Some(lock());
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 53_000));
    r.tick(&mut env, ms(t0, 55_000));
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("League client restarted (port 52315)"), "{log}");
    assert!(log.contains("League client closed"), "{log}");
    assert_eq!(log.matches("League client: couldn't read").count(), 3, "{log}");
    assert_eq!(log.matches("answering again").count(), 1, "{log}");
    assert!(!log.contains("pw"), "the password is never logged");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_live_client_gone_mid_game_is_named_but_not_a_loading_screen() {
    let dir = logs_dir("live-failing");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    // The loading screen: two minutes of refused reads, then the game answers.
    for s in (0..=120).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    env.level(3);
    r.tick(&mut env, ms(t0, 122_000));
    // Mid-game, the Live Client goes for 10 s and comes back.
    env.live = None;
    for s in (124..=134).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    env.level(3);
    r.tick(&mut env, ms(t0, 136_000));
    let log = read_log(&dir, "augur.log");
    assert_eq!(
        log.matches("Live Client: couldn't read").count(),
        1,
        "the loading screen says nothing:\n{log}"
    );
    assert!(
        log.contains("Live Client: couldn't read an answer for 10 s (6 reads): connection refused\n"),
        "{log}"
    );
    assert!(log.contains("Live Client: answering again after 12 s (6 reads without one)\n"), "{log}");
    assert_eq!(log.matches("answering again").count(), 1, "the loading run's end says nothing:\n{log}");
    assert!(!log.contains("Me#1"), "never a riotId");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_that_starts_from_its_live_answer_has_had_one() {
    let dir = logs_dir("live-starts-game");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // No queue in the session: the game starts from the Live answer's mode.
    env.session("InProgress", 0, 77);
    env.level(3);
    r.tick(&mut env, t0);
    assert_eq!(r.status(), Status::InGame);
    env.live = None;
    for s in (2..=12).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains("Live Client: couldn't read an answer for 10 s (6 reads): connection refused\n"),
        "{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_loading_screen_without_a_mayhem_game_says_nothing_after_one() {
    let dir = logs_dir("live-no-game");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // A Mayhem game whose Live Client answered, then its end and the lobby.
    env.session("InProgress", 2400, 77);
    env.level(3);
    r.tick(&mut env, t0);
    assert_eq!(r.status(), Status::InGame);
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 2_000));
    env.session("Lobby", -1, 0);
    r.tick(&mut env, ms(t0, 4_000));
    // A game without a queue (a custom game, say) in its loading screen: the Live Client refuses.
    env.session("InProgress", -1, 78);
    env.live = None;
    for s in (6..=40).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    assert_ne!(r.status(), Status::InGame);
    let log = read_log(&dir, "augur.log");
    assert!(!log.contains("Live Client: couldn't read"), "no Mayhem game, no line:\n{log}");
    assert!(!log.contains("Live Client: answering again"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_said_run_isn_t_ended_by_a_game_augur_doesn_t_follow() {
    let dir = logs_dir("live-other-game");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    // A Mayhem game whose Live Client goes for 10 s and is said, then the game's end.
    env.session("InProgress", 2400, 77);
    env.level(3);
    r.tick(&mut env, t0);
    env.live = None;
    for s in (2..=12).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    env.session("EndOfGame", 2400, 77);
    r.tick(&mut env, ms(t0, 14_000));
    env.session("Lobby", -1, 0);
    r.tick(&mut env, ms(t0, 16_000));
    // A custom game in another mode: its Live Client answers.
    env.session("InProgress", -1, 78);
    env.level(3);
    let classic = env.live.take().map(|(status, body)| (status, body.replace("KIWI", "CLASSIC")));
    env.live = classic;
    for s in (18..=30).step_by(2) {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    assert_ne!(r.status(), Status::InGame);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Live Client: couldn't read an answer").count(), 1, "{log}");
    assert!(
        !log.contains("Live Client: answering again"),
        "another game's answer isn't this run's end:\n{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_champion_the_data_lacks_is_named_once_a_game() {
    let dir = logs_dir("champion-unknown");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.session("InProgress", 2400, 77);
    env.level(3);
    let body = env.live.as_ref().unwrap().1.replace("Annie", "Smolder");
    env.live = Some((200, body));
    for s in [0, 2, 4] {
        r.tick(&mut env, ms(t0, s * 1000));
    }
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Champion Smolder isn't in the data (patch 16.22)\n").count(), 1, "{log}");
    // The session and the Live Client lost for a few reads, then back with the same id: the same game
    // started again, its champion line said.
    let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
    tick_until(&mut r, &mut env, t0, 6_000, 13_000);
    env.lcu.insert(SESSION.into(), session);
    env.live = live;
    tick_until(&mut r, &mut env, t0, 13_000, 17_000);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Mayhem game started").count(), 2, "started again:\n{log}");
    assert_eq!(log.matches("isn't in the data").count(), 1, "the same game: once:\n{log}");
    assert!(!log.contains("Me#1"), "never a riotId");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_session_phase_augur_doesn_t_know_is_named_once_and_three_names_at_most() {
    let dir = logs_dir("phase-unknown");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    for (i, phase) in
        ["Queue2", "Queue2", "Lobby", "Queue3", "Queue4", "Queue5", "Queue2"].into_iter().enumerate()
    {
        env.session(phase, 2400, 0);
        r.tick(&mut env, ms(t0, i as u64 * 2000));
    }
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("League client: a phase Augur doesn't know: ").count(), 3, "{log}");
    assert_eq!(
        log.matches("League client: a phase Augur doesn't know: Queue2\n").count(),
        1,
        "once a name:\n{log}"
    );
    assert!(!log.contains("Queue5"), "3 names at most:\n{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_data_behind_the_game_is_checked_again_when_newer_data_comes() {
    let dir = logs_dir("version-swap");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(SESSION.into(), (404, "{}".into()));
    env.lcu.insert(GAME_VERSION.into(), (200, r#""16.23.734.6363""#.into()));
    r.tick(&mut env, t0);
    let mut newer = pack();
    (newer.patch, newer.aramhex_seq) = ("16.23".into(), 19);
    r.swap_pack(pack(), "Same");
    r.swap_pack(newer, "Updated");
    let log = read_log(&dir, "augur.log");
    assert_eq!(
        log.matches("Data from 16.22; the game is on 16.23.734.6363\n").count(),
        1,
        "once for the pair:\n{log}"
    );
    assert!(log.contains("Data from 16.23 is up to the game's patch (16.23.734.6363) now\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_found_before_it_answered_is_checked_at_the_game_s_start() {
    let dir = logs_dir("version-start");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
    env.lcu.insert(SESSION.into(), (404, "{}".into()));
    r.tick(&mut env, t0);
    assert!(!read_log(&dir, "augur.log").contains("Data from"), "no version yet");
    env.lcu.insert(GAME_VERSION.into(), (200, r#""16.23.734.6363""#.into()));
    env.session("InProgress", 2400, 77);
    env.level(3);
    r.tick(&mut env, ms(t0, 2000));
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Data from 16.22; the game is on 16.23.734.6363\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_update_that_stopped_on_an_error_says_so_on_one_line() {
    let dir = logs_dir("update-panic");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let caught = |f: fn()| std::panic::catch_unwind(f).unwrap_err();
    r.take(update_stopped(caught(|| panic!("boom\n  at the icons\n")).as_ref()));
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains("The startup update stopped on an error: boom; at the icons; what hadn't arrived stays as it was\n"),
        "{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panic_s_message_is_its_text() {
    let caught = |f: fn()| std::panic::catch_unwind(f).unwrap_err();
    assert_eq!(panic_message(caught(|| panic!("boom")).as_ref()), "boom");
    assert_eq!(panic_message(caught(|| panic!("boom {}", 2)).as_ref()), "boom 2");
    assert_eq!(panic_message(caught(|| std::panic::panic_any(7_u8)).as_ref()), "unknown error");
    let FromUpdate::Failed(long) = update_stopped(caught(|| panic!("{}", "x".repeat(300))).as_ref()) else {
        panic!("not Failed")
    };
    assert_eq!(long.chars().count(), 200);
    for blank in [|| panic!(""), || panic!(" \n ")] {
        let FromUpdate::Failed(words) = update_stopped(caught(blank).as_ref()) else { panic!("not Failed") };
        assert_eq!(words, "(no message)");
    }
}
