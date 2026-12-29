use super::*;

/// A Runner with the play styles and the tests' spells, and a client in a champion select of
/// `queue` with `champion` in your cell.
fn in_champ_select<'a>(
    ocr: &'a FakeOcr,
    dir: &Path,
    t0: Instant,
    queue: i64,
    champion: i64,
) -> (Runner<'a>, FakeEnv) {
    let mut r = Runner::new(ocr, pack(), dir, t0).with_spells(spells_of);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_WINDOW), ..FakeEnv::default() };
    env.session("ChampSelect", queue, 0);
    env.champion(champion);
    (r, env)
}

const FLASH: i64 = 4;

const MARK: i64 = 32;

const IGNITE: i64 = 14;

/// In a Mayhem champion select holding Annie with `held`, the client answering a PATCH with
/// `answer`; the spells read.
fn clicking<'a>(
    ocr: &'a FakeOcr,
    dir: &Path,
    t0: Instant,
    held: [i64; 2],
    answer: (u16, &str),
) -> (Runner<'a>, FakeEnv) {
    let (mut r, mut env) = in_champ_select(ocr, dir, t0, 2400, 1);
    env.holding(1, held);
    env.patch.insert(riot::MY_SELECTION.into(), (answer.0, answer.1.into()));
    r.tick(&mut env, t0);
    assert!(r.lobby().is_some());
    (r, env)
}

fn set_of(r: &Runner) -> Option<([i64; 2], bool)> {
    r.lobby().and_then(|l| l.set)
}

#[test]
fn every_spell_click_handled_moves_the_lobby_s_count_even_one_that_sends_nothing() {
    let dir = logs_dir("spells-answered");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [FLASH, MARK], (204, ""));
    let before = r.lobby().unwrap().answered;
    // Already held: nothing is sent, and the click is still handled.
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert_eq!(r.lobby().unwrap().answered, before + 1);
    // Not one of the pairs shown: ignored, and handled.
    r.click_spells(&mut env, [99, 98], ms(t0, 200));
    assert_eq!(r.lobby().unwrap().answered, before + 2);
    assert!(env.patches().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lobby_says_which_pair_you_hold_and_republishes_when_it_changes() {
    let dir = logs_dir("lobby-current");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    env.holding(1, [FLASH, MARK]);
    let shown = std::cell::RefCell::new(Vec::new());
    let mut last = Some(None);
    let mut publish = |l: &Option<Lobby>| shown.borrow_mut().push(l.clone());
    r.tick(&mut env, t0);
    publish_changed(&mut last, r.lobby(), &mut publish);
    assert_eq!(r.lobby().and_then(|l| l.spells.current), Some([FLASH, MARK]));
    // The same pair a second later: nothing new.
    r.tick(&mut env, ms(t0, 1_000));
    publish_changed(&mut last, r.lobby(), &mut publish);
    assert_eq!(shown.borrow().len(), 1);
    // You change a spell in the client: the next read has it, published once.
    env.holding(1, [FLASH, IGNITE]);
    r.tick(&mut env, ms(t0, 2_000));
    publish_changed(&mut last, r.lobby(), &mut publish);
    assert_eq!(r.lobby().and_then(|l| l.spells.current), Some([FLASH, IGNITE]));
    assert_eq!(shown.borrow().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_your_cell_the_lobby_holds_no_current_pair() {
    let dir = logs_dir("lobby-current-none");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    // `champion(id)` writes a session whose cell has no spell ids.
    r.tick(&mut env, t0);
    assert!(r.lobby().is_some());
    assert_eq!(r.lobby().and_then(|l| l.spells.current), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_is_sent_without_a_click() {
    let (dir, ocr, t0) = (logs_dir("spells-no-click"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    for k in 1..60 {
        r.tick(&mut env, ms(t0, k * 500));
    }
    assert!(env.patches().is_empty());
    assert_eq!(set_of(&r), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_sets_the_pair_keeping_a_held_spell_on_its_key() {
    let (dir, ocr, t0) = (logs_dir("spells-click"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    env.asked.clear();
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert_eq!(
        env.asked,
        vec![
            riot::CHAMP_SELECT.to_string(),
            format!("PATCH {} {}", riot::MY_SELECTION, r#"{"spell1Id":32,"spell2Id":4}"#)
        ],
        "the session read again first, then Flash kept on F"
    );
    assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
    assert!(read_log(&dir, "augur").contains("Spells set: Mark (D) + Flash (F)"));
    // The mark shows for two seconds from the pass after the answer, which the loop runs at once.
    r.tick(&mut env, ms(t0, 100));
    let lobby = r.lobby();
    r.tick(&mut env, ms(t0, 1_000));
    assert_eq!(r.lobby(), lobby, "the same lobby: published once");
    r.tick(&mut env, ms(t0, 2_099));
    assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
    r.tick(&mut env, ms(t0, 2_100));
    assert_eq!(set_of(&r), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pair_held_already_sends_nothing_and_shows_set() {
    let (dir, ocr, t0) = (logs_dir("spells-held"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [MARK, FLASH], (204, ""));
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert!(env.patches().is_empty());
    assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
    assert!(read_log(&dir, "augur").contains("Spells already set: Flash + Mark"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refused_request_shows_couldn_t_set_and_logs_the_answer() {
    for (status, body) in [(400, r#"{"message":"Invalid spell"}"#), (500, "oops")] {
        let (dir, ocr, t0) = (logs_dir(&format!("spells-refused-{status}")), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (status, body));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert_eq!(env.patches().len(), 1);
        assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
        let log = read_log(&dir, "augur");
        assert!(log.contains(&format!("Couldn't set the spells: {status} {body}")), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn no_request_without_your_champion_select_session() {
    let (dir, ocr, t0) = (logs_dir("spells-gone"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    // The session is gone between the last read and the click.
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, String::new()));
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert!(env.patches().is_empty());
    assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
    assert!(read_log(&dir, "augur").contains("Couldn't set the spells: champion select didn't answer"));
    // In game: no lobby, and a late click sends nothing.
    env.session("InProgress", 2400, 77);
    r.tick(&mut env, ms(t0, 3_000));
    assert!(r.lobby().is_none());
    env.asked.clear();
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 3_100));
    assert!(env.asked.is_empty(), "{:?}", env.asked);
    assert!(read_log(&dir, "augur").contains("Spell click ignored: not in champion select"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_mark_shows_two_seconds_from_the_pass_after_the_answer() {
    let (dir, ocr, t0) = (logs_dir("spells-answer-time"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    // A slow client: the next pass comes 1.5 s after the click.
    r.tick(&mut env, ms(t0, 1_600));
    r.tick(&mut env, ms(t0, 3_599));
    assert_eq!(set_of(&r), Some(([FLASH, MARK], true)), "still shown: its time counts from 1.6 s");
    r.tick(&mut env, ms(t0, 3_600));
    assert_eq!(set_of(&r), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_takes_the_mark_away() {
    let (dir, ocr, t0) = (logs_dir("spells-reroll-mark"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (400, "no"));
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
    // Zed has Flash + Mark too: the mark was for Annie's.
    env.holding(2, [IGNITE, FLASH]);
    r.tick(&mut env, ms(t0, 1_100));
    assert_eq!(champion_of(&r).as_deref(), Some("Zed"));
    assert_eq!(set_of(&r), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_client_s_answer_is_logged_on_one_line_and_cut_at_200_characters() {
    let (dir, ocr, t0) = (logs_dir("spells-answer-cut"), three_cards(), Instant::now());
    let long = format!("{{\"message\":\"bad\r\nrequest\tnow\"}}{}", "x".repeat(300));
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (400, ""));
    env.patch.insert(riot::MY_SELECTION.into(), (400, long));
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    let log = read_log(&dir, "augur");
    let line = log.lines().find(|l| l.contains("Couldn't set the spells: 400 ")).expect(&log);
    assert!(line.contains(r#"{"message":"bad  request now"}"#), "{line}");
    let answer = line.split("Couldn't set the spells: 400 ").nth(1).unwrap();
    assert_eq!(answer.chars().count(), 200, "{answer}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_request_that_fails_says_why() {
    let (dir, ocr, t0) = (logs_dir("spells-error"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    env.patch.clear();
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
    let log = read_log(&dir, "augur");
    assert!(
        log.contains(
            "Couldn't set the spells: /lol-champ-select/v1/session/my-selection: connection refused"
        ),
        "{log}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_readme_says_what_a_spells_click_does() {
    let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        readme.contains(
            "In champion select it can set your summoner spells when you click a suggestion (the client's \
             own local API, the same one rune and spell import tools use). It never sends game input and \
             never reads game memory."
        ),
        "README.md"
    );
}

#[test]
fn a_click_for_a_champion_you_no_longer_hold_sends_nothing() {
    let (dir, ocr, t0) = (logs_dir("spells-swapped"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    // A bench swap to Zed just before the click, not read yet: the shown pairs are Annie's.
    env.holding(2, [IGNITE, FLASH]);
    r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
    assert!(env.patches().is_empty());
    assert_eq!(set_of(&r), None);
    assert!(read_log(&dir, "augur").contains("Spell click ignored: your champion changed"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_a_pair_no_longer_shown_sends_nothing() {
    let (dir, ocr, t0) = (logs_dir("spells-stale"), three_cards(), Instant::now());
    let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
    env.asked.clear();
    r.click_spells(&mut env, [IGNITE, MARK], ms(t0, 100));
    assert!(env.asked.is_empty(), "{:?}", env.asked);
    assert_eq!(set_of(&r), None);
    assert!(read_log(&dir, "augur").contains("Spell click ignored: not one of the pairs shown"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn champion_of(r: &Runner) -> Option<String> {
    r.lobby().map(|l| l.spells.champion)
}

#[test]
fn the_spells_show_in_a_mayhem_champion_select_only() {
    let dir = logs_dir("lobby-mayhem");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    assert_eq!(r.lobby(), None, "nothing before the first pass");
    r.tick(&mut env, t0);
    let lobby = r.lobby().expect("spells in a Mayhem champion select");
    assert_eq!(lobby.spells, spells_of(&pack(), &styles(), 1).unwrap());
    assert_eq!(lobby.client, Some(CLIENT_WINDOW));
    // Another queue's champion select: no spells, and the session isn't asked for.
    for queue in [450, 420] {
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, queue, 1);
        for at in [0, 1000, 2000] {
            r.tick(&mut env, ms(t0, at));
        }
        assert_eq!(r.lobby(), None, "queue {queue}");
        assert!(!env.asked.iter().any(|a| a == riot::CHAMP_SELECT), "queue {queue}: {:?}", env.asked);
    }
    // The lobby before champion select: none either.
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, t0);
    assert_eq!(r.lobby(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_champion_is_read_about_once_a_second() {
    let dir = logs_dir("lobby-pace");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    assert_eq!(r.tick(&mut env, t0), ms(t0, 1000), "the next read is due in a second");
    let mut at = 0;
    while at < 4000 {
        at += 100;
        r.tick(&mut env, ms(t0, at));
    }
    let reads = env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count();
    assert_eq!(reads, 5, "at 0, 1, 2, 3 and 4 s");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reroll_changes_the_spells_within_a_second() {
    let dir = logs_dir("lobby-reroll");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.tick(&mut env, t0);
    assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
    env.champion(2);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(champion_of(&r).as_deref(), Some("Annie"), "not read again yet");
    r.tick(&mut env, ms(t0, 1000));
    assert_eq!(champion_of(&r).as_deref(), Some("Zed"));
    // A champion without spell data: nothing to show.
    env.champion(3);
    r.tick(&mut env, ms(t0, 2000));
    assert_eq!(r.lobby(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_champion_yet_shows_nothing() {
    let dir = logs_dir("lobby-no-champion");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 0);
    r.tick(&mut env, t0);
    assert_eq!(r.lobby(), None, "the client sends 0 before you have one");
    env.champion(1);
    r.tick(&mut env, ms(t0, 1000));
    assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
    // A session that doesn't read shows nothing.
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, r#"{"message":"No active delegate"}"#.into()));
    r.tick(&mut env, ms(t0, 2000));
    assert_eq!(r.lobby(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_champion_select_read_that_fails_keeps_the_spells_without_a_blink() {
    let dir = logs_dir("lobby-slow-read");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    let mut shown = Some(None);
    let published = std::cell::RefCell::new(Vec::new());
    let mut publish = |l: &Option<Lobby>| published.borrow_mut().push(l.clone());
    let mut tick = |r: &mut Runner, env: &mut FakeEnv, at| {
        r.tick(env, ms(t0, at));
        publish_changed(&mut shown, r.lobby(), &mut publish);
    };
    tick(&mut r, &mut env, 0);
    // A read that runs out its deadline, one the client refuses, and a server error.
    env.timed_out.push(riot::CHAMP_SELECT.into());
    tick(&mut r, &mut env, 1000);
    env.timed_out.clear();
    env.lcu.remove(riot::CHAMP_SELECT);
    tick(&mut r, &mut env, 2000);
    env.lcu.insert(riot::CHAMP_SELECT.into(), (500, "{}".into()));
    tick(&mut r, &mut env, 3000);
    assert_eq!(champion_of(&r).as_deref(), Some("Annie"), "kept through each failed read");
    env.champion(1);
    tick(&mut r, &mut env, 4000);
    assert_eq!(env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count(), 5);
    assert_eq!(published.borrow().len(), 1, "published once: no blink");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slow_champion_select_read_before_any_game_is_no_game_s() {
    let dir = logs_dir("lobby-slow");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.tick(&mut env, t0);
    env.timed_out.push(riot::CHAMP_SELECT.into());
    r.tick(&mut env, ms(t0, 1000));
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains("With no game followed, League took over 0.75 s to answer; Augur keeps trying\n"),
        "{log}"
    );
    assert!(!log.contains("The game's data took over"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_spells_go_when_the_game_loads_on_a_dodge_and_with_the_client() {
    let dir = logs_dir("lobby-clears");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let leave = |env: &mut FakeEnv, how: &str| match how {
        "closed" => {
            (env.lock, env.client) = (None, None);
            env.lcu.clear();
        }
        "no session" => {
            env.lcu.insert(SESSION.into(), (404, r#"{"message":"No gameflow session"}"#.into()));
        }
        phase => env.session(phase, 2400, if phase == "InProgress" { 77 } else { 0 }),
    };
    for how in ["InProgress", "Lobby", "no session", "closed"] {
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        r.tick(&mut env, t0);
        assert!(r.lobby().is_some(), "{how}");
        // On a phase change the champion-select session still answers: the phase decides.
        leave(&mut env, how);
        r.tick(&mut env, ms(t0, 2000));
        assert_eq!(r.lobby(), None, "{how}");
        r.tick(&mut env, ms(t0, 3000));
        assert_eq!(r.lobby(), None, "{how}: and stays gone");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_gameflow_read_keeps_the_spells() {
    let dir = logs_dir("lobby-failed-read");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.tick(&mut env, t0);
    env.timed_out.push(SESSION.into());
    r.tick(&mut env, ms(t0, 2000));
    assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_equal_ticks_publish_the_lobby_once() {
    let dir = logs_dir("lobby-once");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    // Nothing is shown to start with.
    let mut shown = Some(None);
    let published = std::cell::RefCell::new(Vec::new());
    let mut publish = |l: &Option<Lobby>| published.borrow_mut().push(l.clone());
    for at in [0, 100, 200, 1000, 1100] {
        r.tick(&mut env, ms(t0, at));
        publish_changed(&mut shown, r.lobby(), &mut publish);
    }
    assert_eq!(published.borrow().len(), 1);
    assert_eq!(published.borrow()[0].as_ref().map(|l| l.spells.champion.as_str()), Some("Annie"));
    env.session("InProgress", 2400, 77);
    r.tick(&mut env, ms(t0, 2000));
    publish_changed(&mut shown, r.lobby(), &mut publish);
    assert_eq!(published.borrow().len(), 2);
    assert_eq!(published.borrow()[1], None, "cleared when the game loads");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn augur_log_says_each_champion_s_spells_once_and_where_the_panel_goes_when_that_changes() {
    let dir = logs_dir("lobby-log");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    let mut at = 0;
    let mut run_to = |r: &mut Runner, env: &mut FakeEnv, until: u64| {
        while at < until {
            at += 100;
            r.tick(env, ms(t0, at));
        }
    };
    let count = |line: &str| read_log(&dir, "augur.log").matches(line).count();
    let annie = "Spells: Annie — Flash + Mark 52.1% / Flash + Heal 51.0% / Ghost + Mark 49.5%";
    let (left, right, main) = (
        "Spells panel: beside the client (left)",
        "Spells panel: beside the client (right)",
        "Spells panel: in a strip over the client's top right (no room around it)",
    );
    r.tick(&mut env, t0);
    run_to(&mut r, &mut env, 3000);
    assert_eq!((count(annie), count(left)), (1, 1), "{}", read_log(&dir, "augur.log"));
    // Near the monitor's left edge, then maximized, then back.
    let at_x = |x| Some(ClientWindow { rect: Rect { x, ..CLIENT_WINDOW.rect }, ..CLIENT_WINDOW });
    env.client = at_x(100);
    run_to(&mut r, &mut env, 3500);
    env.client = Some(ClientWindow { rect: CLIENT_WINDOW.work, ..CLIENT_WINDOW });
    run_to(&mut r, &mut env, 4000);
    env.client = at_x(500);
    run_to(&mut r, &mut env, 4500);
    assert_eq!((count(left), count(right), count(main)), (2, 1, 1));
    // Behind another window it's still beside the client, only hidden.
    env.client = Some(ClientWindow { foreground: false, ..CLIENT_WINDOW });
    run_to(&mut r, &mut env, 5000);
    assert_eq!(count("Spells panel: "), 4);
    // A reroll, then a session that misses a read: the new champion is said once.
    env.champion(2);
    run_to(&mut r, &mut env, 6000);
    let zed = "Spells: Zed — Flash + Mark 53.0% / Flash + Heal 51.0% / Ghost + Mark 49.5%";
    assert_eq!(count(zed), 1, "{}", read_log(&dir, "augur.log"));
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, "{}".into()));
    run_to(&mut r, &mut env, 7000);
    env.champion(2);
    run_to(&mut r, &mut env, 8000);
    assert_eq!((count(zed), count("Spells panel: ")), (1, 4));
    // The next champion select says both again.
    env.session("InProgress", 2400, 77);
    run_to(&mut r, &mut env, 10_000);
    env.session("ChampSelect", 2400, 0);
    env.champion(1);
    run_to(&mut r, &mut env, 12_000);
    assert_eq!((count(annie), count(left)), (2, 3), "{}", read_log(&dir, "augur.log"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pair_with_too_few_games_reads_few_games_in_the_log_like_on_the_panel() {
    let dir = logs_dir("lobby-log-few");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 5);
    r.tick(&mut env, t0);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Spells: Kayle — Flash + Mark few games\n"), "{log}");
    assert!(!log.contains("0.0%"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn augur_log_says_why_the_spells_are_hidden_or_in_a_strip_and_the_client_window_once() {
    let dir = logs_dir("lobby-log-why");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    let log = || read_log(&dir, "augur.log");
    let count = |line: &str| log().matches(line).count();
    let client = "Client window 1280x720 at 500,100, work area 1920x1040 at 0,0, scale 100%";
    env.client = None;
    r.tick(&mut env, t0);
    assert_eq!(count("Spells panel: hidden (no client window)"), 1, "{}", log());
    assert_eq!(count("Client window "), 0, "no client window to say");
    // Windows parks a minimized window far off-screen: not worth saying.
    let parked = Rect { x: -32000, y: -32000, w: 160, h: 28 };
    env.client = Some(ClientWindow { rect: parked, minimized: true, ..CLIENT_WINDOW });
    r.tick(&mut env, ms(t0, 100));
    assert_eq!(count("Spells panel: hidden (client minimized)"), 1, "{}", log());
    assert_eq!(count("Client window "), 0);
    env.client = Some(CLIENT_WINDOW);
    r.tick(&mut env, ms(t0, 200));
    let maximized = ClientWindow { rect: CLIENT_WINDOW.work, scale: 1.5, ..CLIENT_WINDOW };
    env.client = Some(maximized);
    r.tick(&mut env, ms(t0, 300));
    assert_eq!(
        count("Spells panel: in a strip over the client's top right (no room around it)"),
        1,
        "{}",
        log()
    );
    assert_eq!(count(client), 1, "{}", log());
    assert_eq!(count("Client window "), 1, "once per champion select");
    // The client line comes before where the panel goes.
    let (said, left) = (log().find(client), log().find("Spells panel: beside the client (left)"));
    assert!(said.is_some() && said < left, "{}", log());
    // The next champion select says it again.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 2000));
    env.session("ChampSelect", 2400, 0);
    r.tick(&mut env, ms(t0, 4000));
    let at_150 = "Client window 1920x1040 at 0,0, work area 1920x1040 at 0,0, scale 150%";
    assert_eq!(count(at_150), 1, "{}", log());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_real_mayhem_champion_select_shows_the_built_in_spells_docked_beside_the_client() {
    let dir = logs_dir("lobby-built-in");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    // The built-in data pack and play-style list, and the real spell ranking.
    let mut r = Runner::new(&ocr, DataPack::from_json(crate::STARTER).unwrap(), &dir, t0);
    r.swap_styles(crate::built_in_styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_WINDOW), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    env.champion(1);
    r.tick(&mut env, t0);
    let lobby = r.lobby().expect("Annie has spells in the built-in pack");
    assert_eq!(lobby.spells.champion, "Annie");
    assert!((1..=3).contains(&lobby.spells.pairs.len()), "{:?}", lobby.spells);
    for pair in &lobby.spells.pairs {
        assert!(pair.names.iter().all(|n| !n.is_empty()), "{pair:?}");
        assert!((30.0..70.0).contains(&pair.win_rate), "{pair:?}");
    }
    let client = lobby.client.expect("the client window");
    let at = spells_where(&client, lobby::panel_size(&lobby.spells), lobby::STRIP_HEIGHT);
    assert_eq!(at, augur_ui::shell::Where::Left);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Spells: Annie — "), "{log}");
    assert!(log.contains("Spells panel: beside the client (left)"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_client_window_is_followed_at_every_tick_while_the_spells_show() {
    let dir = logs_dir("lobby-follows");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.tick(&mut env, t0);
    let moved = ClientWindow { rect: Rect { x: 640, y: 180, w: 1280, h: 720 }, ..CLIENT_WINDOW };
    env.client = Some(moved);
    r.tick(&mut env, ms(t0, 100));
    assert_eq!(r.lobby().and_then(|l| l.client), Some(moved));
    let behind = ClientWindow { foreground: false, ..moved };
    env.client = Some(behind);
    r.tick(&mut env, ms(t0, 200));
    assert_eq!(r.lobby().and_then(|l| l.client), Some(behind));
    env.client = None;
    r.tick(&mut env, ms(t0, 300));
    let lobby = r.lobby().expect("the spells stay without a client window");
    assert_eq!(lobby.client, None);
    assert_eq!(env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count(), 1, "read once meanwhile");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_spell_rate_rounds_as_the_panel_does() {
    // 5025 basis points is exactly 50.25: the panel's `percent` rounds it up, `{:.1}` to even.
    assert_eq!(rate_text(50.25), "50.3%");
    assert_eq!(rate_text(52.14), "52.1%");
    assert_eq!(rate_text(0.0), "few games");
}

#[test]
fn augur_log_says_the_bench_in_the_client_s_order_once_per_change() {
    let dir = logs_dir("bench-log");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.swap_pack(bench_pack(), "test");
    let log = || read_log(&dir, "augur.log");
    let count = |line: &str| log().matches(line).count();
    env.benched(1, &[10, 238, 4242]);
    for at in [0, 1000, 2000] {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(count("Bench: Kayle (10), Zed (238), ? (4242)\n"), 1, "{}", log());
    // The same answer as before: no new request, one read a tick.
    let asked = &env.asked;
    assert_eq!(asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count(), 3, "{asked:?}");
    let known = [SESSION, GAME_VERSION, riot::CHAMP_SELECT];
    assert!(asked.iter().all(|a| known.contains(&a.as_str())), "{asked:?}");
    // You swap Annie for Kayle: the new order is said once.
    env.benched(10, &[1, 238, 4242]);
    r.tick(&mut env, ms(t0, 3000));
    r.tick(&mut env, ms(t0, 4000));
    assert_eq!(count("Bench: Annie (1), Zed (238), ? (4242)\n"), 1, "{}", log());
    // A read that fails keeps the bench said: no line.
    env.timed_out.push(riot::CHAMP_SELECT.into());
    r.tick(&mut env, ms(t0, 5000));
    env.timed_out.clear();
    r.tick(&mut env, ms(t0, 6000));
    // A shape that doesn't read is said once, with what was found.
    let plain = r#"{"localPlayerCellId":2,"myTeam":[],"benchChampions":[22]}"#;
    env.lcu.insert(riot::CHAMP_SELECT.into(), (200, plain.into()));
    r.tick(&mut env, ms(t0, 7000));
    r.tick(&mut env, ms(t0, 8000));
    assert_eq!(count("Bench: couldn't read it (bench entry 1 is a number, not an object)\n"), 1, "{}", log());
    assert_eq!(count("Bench: "), 3, "{}", log());
    // Back to the first bench: said again, as it isn't the one said last.
    env.benched(1, &[10, 238, 4242]);
    r.tick(&mut env, ms(t0, 9000));
    assert_eq!(count("Bench: Kayle (10), Zed (238), ? (4242)\n"), 2, "{}", log());
    // The next champion select says its bench again, the same one: leaving reset what was said.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 10_000));
    env.session("ChampSelect", 2400, 0);
    r.tick(&mut env, ms(t0, 12_000));
    assert_eq!(count("Bench: Kayle (10), Zed (238), ? (4242)\n"), 3, "{}", log());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bench_that_keeps_changing_says_forty_lines_then_that_it_stopped() {
    let dir = logs_dir("bench-cap");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.swap_pack(bench_pack(), "test");
    for k in 0..50u64 {
        env.benched(1, if k % 2 == 0 { &[10, 238] } else { &[238, 10] });
        r.tick(&mut env, ms(t0, k * 1000));
    }
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Bench: Kayle (10), Zed (238)\n").count(), 20, "{log}");
    assert_eq!(log.matches("Bench: Zed (238), Kayle (10)\n").count(), 20, "{log}");
    assert_eq!(
        log.matches("Bench: changing too often; no more bench lines this champion select\n").count(),
        1
    );
    assert_eq!(log.matches("Bench: ").count(), 41, "{log}");
    // The next champion select has its own forty: leaving reset the count.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 50_000));
    env.session("ChampSelect", 2400, 0);
    r.tick(&mut env, ms(t0, 52_000));
    assert_eq!(read_log(&dir, "augur.log").matches("Bench: ").count(), 42);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_champion_select_session_writes_no_bench_line_and_keeps_the_one_said() {
    let dir = logs_dir("bench-404");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    r.swap_pack(bench_pack(), "test");
    env.benched(1, &[10, 238]);
    r.tick(&mut env, t0);
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, String::new()));
    r.tick(&mut env, ms(t0, 1000));
    env.benched(1, &[10, 238]);
    r.tick(&mut env, ms(t0, 2000));
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Bench: ").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bench_line_names_each_entry_in_the_client_s_order() {
    let p = bench_pack();
    let full: Vec<i64> = (0..10).map(|k| if k % 2 == 0 { 10 } else { i64::MAX }).collect();
    let line = bench_line(&p, &riot::Bench::Champions(full));
    assert!(line.starts_with("Bench: Kayle (10), ? (9223372036854775807), "), "{line}");
    assert!(line.len() < 300, "{} bytes", line.len());
    assert_eq!(bench_line(&p, &riot::Bench::Champions(vec![])), "Bench: empty");
    assert_eq!(bench_line(&p, &riot::Bench::Off), "Bench: off");
    assert_eq!(bench_line(&p, &riot::Bench::Champions(vec![0, 1])), "Bench: ? (0), Annie (1)");
    assert_eq!(bench_line(&p, &riot::Bench::Unread("x".into())), "Bench: couldn't read it (x)");
}

#[test]
fn augur_log_says_the_client_area_after_the_client_window_once() {
    let dir = logs_dir("lobby-log-area");
    let ocr = FakeOcr(None);
    let t0 = Instant::now();
    let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
    // A client with a frame of Windows' own: its client area sits inside the window.
    env.client = Some(ClientWindow { area: Rect { x: 508, y: 131, w: 1264, h: 681 }, ..CLIENT_WINDOW });
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 1000));
    let log = read_log(&dir, "augur.log");
    let (window, area) = ("Client window 1280x720 at 500,100, ", "Client area 1264x681 at 508,131\n");
    assert_eq!((log.matches(window).count(), log.matches(area).count()), (1, 1), "{log}");
    assert!(log.find(window) < log.find(area), "the window, then its area: {log}");
    // A 1024x576 client with no frame: its area is the window. The next champion select says it.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 3000));
    env.session("ChampSelect", 2400, 0);
    env.client = Some(CLIENT_576);
    r.tick(&mut env, ms(t0, 5000));
    let log = read_log(&dir, "augur.log");
    assert!(
        log.contains("Client window 1024x576 at 448,232, work area 1920x1040 at 0,0, scale 100%\n"),
        "{log}"
    );
    assert!(log.contains("Client area 1024x576 at 448,232\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}
