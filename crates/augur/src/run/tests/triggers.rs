//! When the card reader looks: a test for each trigger and each edge state, driven at the loop's own times; and
//! the picks owed, which the triggers read, as the picks count.

use super::*;
use augur_core::triggers::Trigger;

/// Tick at the times the loop asks for, from `from` to `until` ms after `t0`, the last tick at `until`: the times
/// it asked for, and the times of the passes that captured the screen (the looks), in ms after `t0`.
fn passes_until(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    from: u64,
    until: u64,
) -> (Vec<u64>, Vec<u64>) {
    let (mut at, mut asked, mut looked) = (from, Vec::new(), Vec::new());
    loop {
        let before = looks(env);
        let next = after(t0, tick_at(r, env, ms(t0, at)));
        asked.push(next);
        if looks(env) > before {
            looked.push(at);
        }
        if at >= until {
            return (asked, looked);
        }
        at = next.clamp(at + 1, until);
    }
}

/// The looks `passes_until` finds.
fn looks_until(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, until: u64) -> Vec<u64> {
    passes_until(r, env, t0, from, until).1
}

/// `passes_until`, each pass noted in `passes` with its time and whether the hook was on after it: the looks.
fn looks_noting(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    from: u64,
    until: u64,
    passes: &mut Vec<(u64, bool)>,
) -> Vec<u64> {
    let (mut at, mut looked) = (from, Vec::new());
    loop {
        let before = looks(env);
        let next = after(t0, tick_at(r, env, ms(t0, at)));
        passes.push((at, env.listening));
        if looks(env) > before {
            looked.push(at);
        }
        if at >= until {
            return looked;
        }
        at = next.clamp(at + 1, until);
    }
}

/// The gaps between `looks`, in ms.
fn gaps(looks: &[u64]) -> Vec<u64> {
    looks.windows(2).map(|w| w[1] - w[0]).collect()
}

/// Every `step` ms from `from`, before `to`.
fn every(from: u64, to: u64, step: usize) -> Vec<u64> {
    (from..to).step_by(step).collect()
}

/// `at` in ms after `t0`.
fn after(t0: Instant, at: Instant) -> u64 {
    at.saturating_duration_since(t0).as_millis() as u64
}

/// When the next Live Client read is due, in ms after `t0`.
fn next_live(r: &Runner, t0: Instant) -> u64 {
    after(t0, r.next_live)
}

/// A Mayhem game whose first answer, at `t0`, says level `level`, alive: League in front at `CLIENT`, with no
/// cards on its screen.
fn game_from(r: &mut Runner, env: &mut FakeEnv, t0: Instant, level: i64) {
    in_mayhem_game(env);
    env.build(level, false);
    at_client(env, CLIENT, false);
    tick_at(r, env, t0);
}

/// Cards reading `names`, in the first slots of three, up on League's screen at `CLIENT`.
fn cards(env: &mut FakeEnv, ocr: &Script, names: &[&str]) {
    *ocr.0.borrow_mut() = names.iter().zip([0.26, 0.5, 0.74]).map(|(name, x)| line(name, x)).collect();
    env.screen = Some(screen_of(env, true));
}

/// Tick every 50 ms from `from` until a look reads the cards, at most until `cap`: that look's time.
fn read_by(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, cap: u64) -> u64 {
    tick_while(r, env, t0, from, cap, "read", |r, _, _| !r.game.tracker.cards_up())
}

/// Card `slot` of the cards up clicked at `at` ms after `t0`, the click taken at the next look, then the cards
/// gone: their pick is recorded at the fifth look without them. That look's time.
fn pick_at(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, at: u64, slot: usize) -> u64 {
    click_card(env, CLIENT, slot);
    let clicked = tick_until_look(r, env, t0, at, at + 1_000);
    ocr.0.borrow_mut().clear();
    close_cards(r, env, t0, clicked)
}

/// Cards reading `names` put up at `at`, read by a look before `cap`, and their first card picked: the time of
/// the pick.
fn up_and_picked(
    r: &mut Runner,
    env: &mut FakeEnv,
    ocr: &Script,
    t0: Instant,
    (at, cap): (u64, u64),
    names: &[&str],
) -> u64 {
    cards(env, ocr, names);
    let up = read_by(r, env, t0, at, cap);
    pick_at(r, env, ocr, t0, up, 0)
}

/// A Live Client answer at `level` whose player list has no entry for you (`Me#1`): another player's only.
fn no_entry(env: &mut FakeEnv, level: i64) {
    let body = format!(
        r#"{{"activePlayer":{{"level":{level},"riotId":"Me#1"}},
                "allPlayers":[{{"riotId":"Other#2","championName":"Annie","isDead":true,
                                "rawChampionName":"game_character_displayname_Annie"}}],
                "gameData":{{"gameMode":"KIWI","gameTime":{:?}}}}}"#,
        env.clock.max(JUST_STARTED)
    );
    env.live = Some((200, body));
}

/// What a new screen at a death says when the count owes nothing there.
const NOTHING_OWED: &str = "Cards at a death with nothing owed";

/// What the first look Augur makes while it can't tell whether you're dead says, once a game.
const CANT_TELL: &str = "Card reader: can't tell from the Live Client whether you're dead (no entry for \
                         you, or no answer for 10 s); looking as before until it can";

/// The session and the Live Client both lost from `at`: the game ends within 20 s. When that is.
fn lose(r: &mut Runner, env: &mut FakeEnv, t0: Instant, at: u64) -> u64 {
    env.lock = None;
    env.lcu.remove(SESSION);
    env.live = None;
    tick_until(r, env, t0, at, at + 20_000);
    assert!(r.watcher.game().is_none(), "the game ended");
    at + 20_000
}

#[test]
fn level_3_s_cards_wait_5_s_then_are_looked_for_each_half_second_until_the_pick() {
    let dir = logs_dir("triggers-start");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // The game's start: level 1, then level 3 at the next answer. Its cards come 7 s on at the earliest.
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    let (asked, looks) = passes_until(&mut r, &mut env, t0, 0, level3 + 8_600);
    assert!(asked.contains(&(level3 + 5_000)), "the first look wakes the loop, between the polls: {asked:?}");
    assert_eq!(looks, every(level3 + 5_000, level3 + 9_000, 500), "none for 5 s, then each half second");
    // The cards at 9 s: read at that look, and picked.
    unhide(&mut env, &ocr);
    tick_until(&mut r, &mut env, t0, level3 + 8_600, level3 + 9_000);
    assert!(r.game.tracker.cards_up());
    let picked = pick_at(&mut r, &mut env, &ocr, t0, level3 + 9_000, 0);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    let looks = looks_until(&mut r, &mut env, t0, picked, picked + 20_000);
    assert_eq!(looks, every(picked + 500, picked + 4_000, 500), "the pick's 4 s, then none");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn level_3_s_looks_stop_after_2_min_without_a_pick_and_the_next_death_looks_whole() {
    let dir = logs_dir("triggers-start-cap");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, 0, level3 + 140_000);
    assert_eq!(looks, every(level3 + 5_000, level3 + 125_000, 500), "2 min from the first look");
    // The pick still owed, the next death is looked at from 1 s after it's learned, all of it.
    env.build(3, true);
    let died = next_live(&r, t0);
    let mut looks = looks_until(&mut r, &mut env, t0, level3 + 140_000, died + 30_000);
    env.build(3, false);
    let alive = next_live(&r, t0);
    looks.extend(looks_until(&mut r, &mut env, t0, died + 30_000, alive + 20_000));
    assert_eq!(looks, every(died + 1_000, alive, 500), "until the answer that says alive");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pick_level_reached_alive_gets_a_look_at_once_then_5_s_then_none() {
    let dir = logs_dir("triggers-level");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, picked + 6_000, level7 + 30_000);
    assert_eq!(looks, every(level7, level7 + 5_000, 500), "a look in the pass that learns it, then 5 s");
    assert_eq!(r.owed(7), 1, "owed alive: none of its own until a death");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_with_a_pick_owed_is_looked_at_from_1_s_until_the_respawn() {
    let dir = logs_dir("triggers-death-owed");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    env.build(7, false);
    tick_until(&mut r, &mut env, t0, picked, picked + 12_000);
    assert_eq!(r.owed(7), 1);
    env.build(7, true);
    let died = next_live(&r, t0);
    let mut looks = looks_until(&mut r, &mut env, t0, picked + 12_000, died + 15_000);
    env.build(7, false);
    let alive = next_live(&r, t0);
    looks.extend(looks_until(&mut r, &mut env, t0, died + 15_000, alive + 10_000));
    assert_eq!(looks, every(died + 1_000, alive, 500), "from 1 s after the death is learned to the respawn");
    // The next death, revived inside its check with the pick still owed: a screen there is read at the
    // check's look, and as the count owes a pick, nothing more is said.
    env.build(7, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 10_000, died + 1_000);
    env.build(7, false);
    tick_until(&mut r, &mut env, t0, died + 1_000, died + 2_000);
    assert_eq!(r.dead(ms(t0, died + 2_000)), Some(false), "revived");
    assert_eq!(r.scan_for(7, ms(t0, died + 2_500)), Some(ScanFor::By(Trigger::DeathCheck)));
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    assert_eq!(read_by(&mut r, &mut env, t0, died + 2_000, died + 3_000), died + 2_500);
    assert!(!this_game(&dir).contains(NOTHING_OWED), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_with_nothing_owed_gets_its_5_s_check_and_a_card_there_is_read() {
    let dir = logs_dir("triggers-death-check");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, picked + 6_000, died + 20_000);
    assert_eq!(looks, every(died + 1_000, died + 6_000, 500), "its 5 s, then none however long it lasts");
    // The next death, with a screen shown 2 s in: read at the check's next look.
    env.build(3, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 20_000, alive + 10_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 10_000, died + 2_000);
    cards(&mut env, &ocr, &["Blade Waltz", "Symphony of War"]);
    tick_until(&mut r, &mut env, t0, died + 2_000, died + 2_500);
    assert!(r.game.tracker.cards_up(), "read half a second on");
    // The count owes nothing there, and the screen says so, once: its next look says nothing.
    let said =
        || this_game(&dir).matches("Cards at a death with nothing owed (level 3, 1 pick counted)").count();
    assert_eq!(said(), 1, "{}", this_game(&dir));
    tick_until(&mut r, &mut env, t0, died + 2_500, died + 2_700);
    assert_eq!(said(), 1, "its next look");
    // Picked, and the same screen back at the next death's check: reopened, its cards come again, and say
    // nothing more.
    let picked = pick_at(&mut r, &mut env, &ocr, t0, died + 2_700, 0);
    env.build(3, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, picked, alive + 10_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 10_000, died + 2_000);
    cards(&mut env, &ocr, &["Blade Waltz", "Symphony of War"]);
    assert_eq!(r.scan_for(3, ms(t0, died + 2_500)), Some(ScanFor::By(Trigger::DeathCheck)));
    tick_until(&mut r, &mut env, t0, died + 2_000, died + 2_500);
    assert!(
        this_game(&dir).contains("The same cards are back: that close wasn't a pick"),
        "{}",
        this_game(&dir)
    );
    assert_eq!(said(), 1, "reopened");
    assert_eq!(this_game(&dir).matches(NOTHING_OWED).count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_pick_looks_4_s_and_a_screen_that_follows_is_read() {
    let dir = logs_dir("triggers-after-pick");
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
    // The event's screen at once: read in the pick's 4 s, and picked.
    let second = up_and_picked(&mut r, &mut env, &ocr, t0, (first, first + 1_000), &["Blade Waltz", "POWER"]);
    assert_eq!(r.game.tracker.known(), vec![3, EVENT_CARDS[0]]);
    let looks = looks_until(&mut r, &mut env, t0, second, second + 20_000);
    assert_eq!(looks, every(second + 500, second + 4_000, 500), "the second pick's own 4 s, then none");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_level_up_while_dead_looks_5_s_and_alive_it_doesn_t() {
    let dir = logs_dir("triggers-level-dead");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(4, false);
    let level4 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, picked + 6_000, level4 + 6_000);
    assert_eq!(looks, Vec::<u64>::new(), "alive: nothing");
    // One answer brings a level-up and the death: its own dead says so, so that pass looks. The death's check
    // follows.
    env.build(5, true);
    let level5 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, level4 + 6_000, level5 + 10_000);
    assert_eq!(looks, every(level5, level5 + 6_000, 500), "at once, then 5 s and the check");
    // Still dead past the check: another level-up looks 5 s.
    env.build(6, true);
    let level6 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, level5 + 10_000, level6 + 10_000);
    assert_eq!(looks, every(level6, level6 + 5_000, 500), "dead: 5 s from the level-up");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Level 3 picked, then dead past the death's check with nothing owed: level 4, with League behind at the pass that
/// learns it when `behind` (its look is missed), else in front. League in front from the next look, and a screen
/// up a second after the level-up, read by that look. The game's log, and the end line's looks so far.
fn level_up_while_dead_read(name: &str, behind: bool) -> (String, String) {
    let dir = logs_dir(name);
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, picked + 6_000, died + 10_000);
    env.window = Some(Window { rect: CLIENT, foreground: !behind });
    env.build(4, true);
    let level4 = next_live(&r, t0);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, died + 10_000, level4);
    assert_eq!(looks(&env) - before, usize::from(!behind), "the level-up's pass");
    env.window = Some(Window { rect: CLIENT, foreground: true });
    tick_until(&mut r, &mut env, t0, level4, level4 + 500);
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    assert_eq!(r.scan_for(4, ms(t0, level4 + 1_000)), Some(ScanFor::By(Trigger::LevelUpDead)));
    assert_eq!(read_by(&mut r, &mut env, t0, level4 + 500, level4 + 1_500), level4 + 1_000);
    let game = this_game(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    (game, r.game.reader.lines()[1].clone())
}

#[test]
fn a_level_up_while_dead_with_a_missed_look_says_no_nothing_owed_line() {
    let (game, line) = level_up_while_dead_read("triggers-level-dead-missed", true);
    assert!(game.contains("Cards: A Blade Waltz | S Mystic Punch"), "{game}");
    assert!(line.contains("; level-up while dead 2, cards 1× after 1 s; "), "{line}");
    // The card may be the one the missed look was owed.
    assert!(!game.contains(NOTHING_OWED), "{game}");
}

#[test]
fn a_level_up_while_dead_alone_says_the_nothing_owed_line() {
    let (game, line) = level_up_while_dead_read("triggers-level-dead-alone", false);
    assert!(line.contains("; level-up while dead 3, cards 1× after 1 s; "), "{line}");
    assert_eq!(
        game.matches("Cards at a death with nothing owed (level 4, 1 pick counted)").count(),
        1,
        "{game}"
    );
}

#[test]
fn with_nothing_owed_alive_the_reader_makes_no_capture_and_wakes_only_for_the_polls() {
    let dir = logs_dir("triggers-quiet");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 4_000);
    // After the pick's 4 s, alive with nothing owed: the loop wakes for the polls (2 s) alone.
    let (asked, looks) = passes_until(&mut r, &mut env, t0, picked + 4_000, picked + 60_000);
    assert_eq!(looks, Vec::<u64>::new());
    assert!(asked.iter().all(|at| at % 2_000 == 0), "the polls only: {asked:?}");
    // Dead with nothing owed: the check, then the polls (half a second dead) alone.
    env.build(3, true);
    let died = next_live(&r, t0);
    let (asked, looks) = passes_until(&mut r, &mut env, t0, picked + 60_000, died + 30_000);
    assert_eq!(looks, every(died + 1_000, died + 6_000, 500), "the death's check");
    let late: Vec<u64> = asked.into_iter().filter(|at| *at > died + 6_000).collect();
    assert_eq!(late, every(died + 6_500, died + 30_501, 500), "the dead polls only");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_learned_brings_the_loop_awake_for_its_first_look() {
    let dir = logs_dir("triggers-death-wake");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, picked + 6_000, died);
    // Revived at the next answer: alive, so the poll after it is 2 s on, past the death's first look.
    env.build(3, false);
    tick_until(&mut r, &mut env, t0, died, died + 500);
    assert_eq!(next_live(&r, t0), died + 2_500);
    let (asked, looks) = passes_until(&mut r, &mut env, t0, died + 500, died + 3_000);
    assert_eq!(asked.first(), Some(&(died + 1_000)), "the wake");
    assert_eq!(looks.first(), Some(&(died + 1_000)), "its look");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_s_first_look_comes_1_s_after_it_is_learned_whatever_the_slow_look_before_it() {
    let dir = logs_dir("triggers-death-after-slow");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, read and hidden with no click, nothing owed: past the watch, a look each 1.5 s.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let looks = looks_until(&mut r, &mut env, t0, hidden, hidden + 22_000);
    let past: Vec<u64> = looks.into_iter().filter(|at| *at >= hidden + 20_000).collect();
    assert_eq!(past, every(hidden + 20_000, hidden + 22_000, 1_500));
    // A death learned 0.4 s after such a look, whose next would come 1.1 s after it: its check still starts 1 s
    // after it, the next of those looks once the check is over.
    env.build(3, true);
    let died = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, hidden + 22_000, died + 7_500);
    let want =
        [vec![died - 400], every(died + 1_000, died + 6_000, 500), every(died + 6_000, died + 7_501, 1_500)]
            .concat();
    assert_eq!(looks, want, "the death's check from 1 s after it's learned, past the slow look's floor");
    // Alive again, and a death learned 0.5 s before such a look: that look comes in the death's first second, and
    // the check still starts 1 s after the death.
    env.build(3, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 7_500, alive + 1_200);
    env.build(3, true);
    let died = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, alive + 1_200, died + 7_500);
    let want =
        [vec![died + 500], every(died + 1_000, died + 6_000, 500), every(died + 6_000, died + 7_501, 1_500)]
            .concat();
    assert_eq!(looks, want, "a slow look inside the death's first second sets no floor past its check");
    // The same with League behind at that slow look: it's missed, and the check still starts 1 s after the death.
    env.build(3, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 7_500, alive + 1_200);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 1_200, died + 400);
    env.window = Some(Window { rect: CLIENT, foreground: false });
    let mut looks = looks_until(&mut r, &mut env, t0, died + 400, died + 600);
    assert_eq!(r.scan_for(3, ms(t0, died + 600)), Some(ScanFor::By(Trigger::Missed)), "missed");
    env.window = Some(Window { rect: CLIENT, foreground: true });
    looks.extend(looks_until(&mut r, &mut env, t0, died + 600, died + 7_500));
    let want = [every(died + 1_000, died + 6_000, 500), every(died + 6_000, died + 7_501, 1_500)].concat();
    assert_eq!(looks, want, "a slow look missed in the death's first second sets no floor past its check");
    // And with the captures failing for over 5 s, a try each 1.5 s: a failing capture keeps the heartbeat across a
    // death.
    env.build(3, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 7_500, alive + 500);
    env.screen = None;
    tick_until(&mut r, &mut env, t0, alive + 500, alive + 9_200);
    env.build(3, true);
    let died = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, alive + 9_200, died + 7_000);
    assert_eq!(looks, every(died + 500, died + 7_001, 1_500), "the heartbeat through the death");
    // Can't tell: a game with level 3 picked, its Live Client quiet after an answer. 10 s on that answer is stale, a
    // look each 1.5 s; the answer back 12 s on says dead, 0.499 s after such a look.
    let quiet = logs_dir("triggers-death-after-cant-tell");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let mut r = Runner::new(&ocr, pack(), &quiet, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    let answered = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, answered);
    env.live = None;
    let looks = looks_until(&mut r, &mut env, t0, answered, answered + 11_800);
    assert_eq!(looks, vec![answered + 10_001, answered + 11_501], "can't tell: a look each 1.5 s");
    env.build(3, true);
    let died = next_live(&r, t0);
    assert_eq!(died, answered + 12_000);
    let looks = looks_until(&mut r, &mut env, t0, answered + 11_800, died + 7_000);
    assert_eq!(
        looks,
        every(died + 1_000, died + 6_000, 500),
        "the check from 1 s after the death, not 1 ms later"
    );
    let _ = std::fs::remove_dir_all(&quiet);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_cards_up_keep_their_pace_through_a_death_learned_while_they_show() {
    let dir = logs_dir("triggers-death-cards-up");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, read: a look each 0.2 s while it shows.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let polled = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, up, polled);
    // A death learned at the next answer. A pass late by up to 0.2 s (a long look) puts a look 50 ms before it, so
    // one comes 50 ms before the death's first look.
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, polled, died - 250);
    let looks = looks_until(&mut r, &mut env, t0, died - 50, died + 3_000);
    assert_eq!(looks, every(died - 50, died + 3_000, 200), "a look each 0.2 s: gaps {:?}", gaps(&looks));
    assert!(r.game.tracker.cards_up(), "still read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn captures_failing_keep_the_heartbeat_through_a_death_learned_just_after_a_try() {
    let dir = logs_dir("triggers-death-failing");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Level 3 owed alive, and every capture failing: the start's tries each half second, then each 1.5 s once
    // they've failed for 5 s.
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    env.screen = None;
    let tries = looks_until(&mut r, &mut env, t0, 0, level3 + 11_000);
    assert_eq!(tries, every(level3 + 5_000, level3 + 10_001, 500));
    assert_eq!(r.game.next_scan.map(|at| after(t0, at)), Some(level3 + 11_500), "then the heartbeat's");
    // A death learned at the next answer, 0.4 s after a try (its pass 0.1 s late): the next try still 1.5 s on.
    env.build(3, true);
    let died = next_live(&r, t0);
    assert_eq!(died, level3 + 12_000);
    let tries = looks_until(&mut r, &mut env, t0, died - 400, died + 6_000);
    assert_eq!(tries, every(died - 400, died + 6_000, 1_500), "the heartbeat: gaps {:?}", gaps(&tries));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A click away from the cards, on League at `CLIENT`.
const AWAY: (i32, i32) = (CLIENT.x + 10, CLIENT.y + 10);

/// Level 3 picked, then a second screen read and hidden with no click, nothing owed, and left so past its
/// 2 min of looks: nothing holds a look, no floor is left, the hook is still on. When that is, in ms after
/// `t0`.
fn hidden_past_their_looks(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant) -> u64 {
    let first = pick_symphony(r, env, ocr, t0, 3, &[]);
    cards(env, ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(r, env, t0, first, first + 1_000);
    let hidden = hide(r, env, ocr, t0, up);
    tick_until(r, env, t0, hidden, hidden + 141_000);
    assert!(r.game.tracker.hidden() && r.listening, "still hidden, the hook on");
    assert_eq!(r.game.next_scan, None, "no floor left");
    hidden + 141_000
}

#[test]
fn a_click_s_look_just_before_a_death_s_first_look_leaves_that_look_at_1_s() {
    let dir = logs_dir("triggers-click-look-before-death");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let past = hidden_past_their_looks(&mut r, &mut env, &ocr, t0);
    // A death learned, then a click 0.9 s on: a look at once, made for the hidden cards. The death's check still
    // starts 1 s after the death is learned.
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, past, died + 850);
    env.clicks = vec![AWAY];
    let seen = looks_until(&mut r, &mut env, t0, died + 900, died + 7_000);
    let want = [vec![died + 900], every(died + 1_000, died + 6_000, 500)].concat();
    assert_eq!(seen, want, "gaps {:?}", gaps(&seen));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_a_deaf_hook_still_held_at_a_look_just_before_a_death_s_first_look_leaves_that_look_at_1_s() {
    let dir = logs_dir("triggers-deaf-hook-click-before-death");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let past = hidden_past_their_looks(&mut r, &mut env, &ocr, t0);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, past, died + 800);
    // The hook goes deaf: the mouse moves and it counts nothing. A pass with no look asks once: not enough.
    (env.mouse_moving, env.hook_deaf) = (true, true);
    tick_at(&mut r, &mut env, ms(t0, died + 850));
    assert_eq!(r.game.hook_restarts, 0, "one ask alone");
    // A click 0.9 s on brings a look, and the hook holds another as it captures. Started again after that look,
    // it hands that click on to wait for the next. The death's check still starts 1 s after the death.
    env.clicks = vec![AWAY];
    env.click_on_capture = Some((looks(&env) + 1, AWAY));
    let seen = looks_until(&mut r, &mut env, t0, died + 900, died + 7_000);
    assert_eq!(r.game.hook_restarts, 1, "started again after that look");
    let want = [vec![died + 900], every(died + 1_000, died + 6_000, 500)].concat();
    assert_eq!(seen, want, "gaps {:?}", gaps(&seen));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_in_the_watch_keep_their_pace_through_a_death_learned_then() {
    let dir = logs_dir("triggers-death-hidden-watch");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, read and hidden with no click: a look each 0.2 s in the watch.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let polled = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, hidden, polled);
    // A death learned at the next answer, inside the watch. A pass 0.2 s late puts a look 50 ms before it, so
    // one comes 50 ms before the death's first look: the watch's pace holds through it.
    env.build(3, true);
    let died = next_live(&r, t0);
    assert!(died + 3_000 < hidden + 20_000, "inside the watch");
    tick_until(&mut r, &mut env, t0, polled, died - 250);
    let seen = looks_until(&mut r, &mut env, t0, died - 50, died + 3_000);
    assert_eq!(seen, every(died - 50, died + 3_000, 200), "a look each 0.2 s: gaps {:?}", gaps(&seen));
    assert!(r.game.tracker.hidden(), "still hidden");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_hidden_cards_in_the_watch_keeps_their_pace_through_a_death_s_first_look() {
    let dir = logs_dir("triggers-death-hidden-watch-click");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, read and hidden with no click: a look each 0.2 s in the watch.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let polled = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, hidden, polled);
    // A death learned at the next answer, inside the watch, its looks 50 ms off the death's first look (as in
    // the test before). A click at a pass between two of them, 25 ms before that first look, takes the watch's
    // next look no sooner: in the watch the click's gap is the watch's pace.
    env.build(3, true);
    let died = next_live(&r, t0);
    assert!(died + 3_000 < hidden + 20_000, "inside the watch");
    tick_until(&mut r, &mut env, t0, polled, died - 250);
    let mut seen = looks_until(&mut r, &mut env, t0, died - 50, died + 950);
    env.clicks = vec![AWAY];
    tick_at(&mut r, &mut env, ms(t0, died + 975));
    seen.extend(looks_until(&mut r, &mut env, t0, died + 1_000, died + 3_000));
    assert_eq!(seen, every(died - 50, died + 3_000, 200), "a look each 0.2 s: gaps {:?}", gaps(&seen));
    assert!(r.game.tracker.hidden(), "still hidden");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_click_on_hidden_cards_just_before_a_death_s_first_look_leaves_that_look_at_1_s() {
    let dir = logs_dir("triggers-click-before-death");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let past = hidden_past_their_looks(&mut r, &mut env, &ocr, t0);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, past, died + 550);
    // A click 0.6 s after the death is learned: a look at once, whose 0.2 s floor then goes with nothing
    // holding.
    env.clicks = vec![AWAY];
    assert_eq!(looks_until(&mut r, &mut env, t0, died + 600, died + 850), vec![died + 600]);
    assert_eq!(r.game.next_scan, None, "its floor gone");
    // Another 0.9 s on, which the click's gap would hold to 1.1 s: the death's check still starts at 1 s.
    env.clicks = vec![AWAY];
    let seen = looks_until(&mut r, &mut env, t0, died + 900, died + 7_000);
    assert_eq!(seen, every(died + 1_000, died + 6_000, 500), "gaps {:?}", gaps(&seen));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn captures_failing_keep_the_heartbeat_through_a_pick_level_read_between_two_tries() {
    let dir = logs_dir("triggers-level-failing");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Level 3 owed alive, every capture failing: the start's tries each half second, then each 1.5 s once
    // they've failed for 5 s.
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    env.screen = None;
    let tries = looks_until(&mut r, &mut env, t0, 0, level3 + 13_100);
    let want = [every(level3 + 5_000, level3 + 10_001, 500), vec![level3 + 11_500, level3 + 13_000]].concat();
    assert_eq!(tries, want);
    // Level 7 read 1 s after a try: the next try still 1.5 s after it, then each 1.5 s.
    env.build(7, false);
    let level7 = next_live(&r, t0);
    assert_eq!(level7, level3 + 14_000);
    let tries = looks_until(&mut r, &mut env, t0, level3 + 13_100, level7 + 6_000);
    assert_eq!(tries, every(level3 + 14_500, level7 + 6_000, 1_500), "gaps {:?}", gaps(&tries));
    let opened = r.game.triggers.since(Trigger::PickLevel, ms(t0, level7 + 500));
    assert_eq!(opened, Duration::from_millis(500), "level 7's trigger opened all the same");
    // Another game, captures failing for less than 5 s: a pick level still brings a try in its own pass, as
    // the normal pace does.
    let early = logs_dir("triggers-level-failing-early");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let mut r = Runner::new(&ocr, pack(), &early, t0);
    let mut env = FakeEnv::default();
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    let first = looks_until(&mut r, &mut env, t0, 0, level3 + 5_000);
    assert_eq!(first, vec![level3 + 5_000], "the start's first look");
    // The next pass 0.2 s late, its capture failing; level 7 at the answer after it, 0.3 s on.
    env.screen = None;
    env.build(7, false);
    assert_eq!(next_live(&r, t0), level3 + 6_000);
    let tries = looks_until(&mut r, &mut env, t0, level3 + 5_700, level3 + 6_100);
    assert_eq!(tries, vec![level3 + 5_700, level3 + 6_000], "the pick level's try in its pass");
    let _ = std::fs::remove_dir_all(&early);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn captures_failing_before_the_start_s_wait_ends_keep_the_heartbeat_through_its_first_try() {
    let dir = logs_dir("triggers-start-failing");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Level 1 with no entry for you: Augur can't tell whether you're dead, so it tries each 1.5 s, and every
    // capture fails. From the first, the missed look holds: each half second, then each 1.5 s once they've
    // failed for 5 s.
    in_mayhem_game(&mut env);
    no_entry(&mut env, 1);
    at_client(&mut env, CLIENT, false);
    env.screen = None;
    let tries = looks_until(&mut r, &mut env, t0, 0, 9_000);
    assert_eq!(tries, [vec![0], every(1_500, 5_001, 500), vec![6_500, 8_000]].concat());
    // Level 3 with your entry at the next answer: the start opens 5 s on, between two tries. Its first try is
    // the next one, 1.5 s after the last: a failing capture keeps the heartbeat.
    env.build(3, false);
    let level3 = next_live(&r, t0);
    assert_eq!(level3, 10_000);
    let tries = looks_until(&mut r, &mut env, t0, 9_000, level3 + 10_000);
    assert_eq!(tries, every(9_500, level3 + 10_001, 1_500), "gaps {:?}", gaps(&tries));
    let first = tries.iter().find(|at| **at >= level3 + 5_000);
    assert_eq!(first, Some(&(level3 + 5_500)), "0.5 s after it opens");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn level_21_owes_a_fifth_pick_and_its_pick_counts() {
    let dir = logs_dir("triggers-21");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // The four pick levels' picks, each screen sharing no card with the one before.
    let (one, two) = (["Mystic Punch", "Sneakerhead"], ["Blade Waltz", "Symphony of War"]);
    game_from(&mut r, &mut env, t0, 3);
    let mut at = up_and_picked(&mut r, &mut env, &ocr, t0, (0, 1_000), &one);
    for (level, names) in [(7, two), (11, one), (15, two)] {
        env.build(level, false);
        let learned = next_live(&r, t0);
        tick_until(&mut r, &mut env, t0, at, learned);
        at = up_and_picked(&mut r, &mut env, &ocr, t0, (learned, learned + 1_000), &names);
    }
    assert_eq!((levels(&r), r.owed(15)), (vec![true; 4], 0));
    tick_until(&mut r, &mut env, t0, at, at + 6_000);
    // Level 21: a fifth pick owed, a look at once.
    env.build(21, false);
    let level21 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, at + 6_000, level21);
    assert_eq!(looks, [level21], "the pass that learns it");
    assert_eq!(r.owed(21), 1);
    up_and_picked(&mut r, &mut env, &ocr, t0, (level21, level21 + 1_000), &one);
    assert_eq!((levels(&r), r.owed(21)), (vec![true; 5], 0), "it counts for level 21");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_game_started_again_at_level_9_with_its_picks_looks_5_s_and_owes_none() {
    let dir = logs_dir("triggers-again-9");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    game_from(&mut r, &mut env, t0, 3);
    let at = up_and_picked(&mut r, &mut env, &ocr, t0, (0, 1_000), &["Mystic Punch", "Sneakerhead"]);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, at, level7);
    let next = ["Blade Waltz", "Symphony of War"];
    let at = up_and_picked(&mut r, &mut env, &ocr, t0, (level7, level7 + 1_000), &next);
    assert_eq!(r.regular_picks(), 2);
    // Lost, then the same game again, its first answer at level 9: a pick level's 5 s, and nothing owed.
    let lost = lose(&mut r, &mut env, t0, at);
    env.lock = Some(lock());
    env.session("InProgress", 2400, 77);
    env.build(9, false);
    // Its first answer: at the client's next check, or the Live Client's next read if that's later.
    let again = after(t0, r.next_client.max(r.next_live));
    let looks = looks_until(&mut r, &mut env, t0, lost, again + 20_000);
    assert_eq!(looks, every(again, again + 5_000, 500), "{}", this_game(&dir));
    assert!(this_game(&dir).contains("The same game started again"), "{}", this_game(&dir));
    assert_eq!((r.game.tracker.picks().len(), r.owed(9)), (2, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_same_game_started_again_at_level_3_with_the_cards_up_looks_at_once_and_records_the_pick() {
    let dir = logs_dir("triggers-again-3");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // A real start, level 1 then 3; lost within the start's wait.
    game_from(&mut r, &mut env, t0, 1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, 0, level3);
    let lost = lose(&mut r, &mut env, t0, level3);
    // The same game again with the cards up: its first answer, level 3, brings a capture in that pass.
    env.lock = Some(lock());
    env.session("InProgress", 2400, 77);
    env.build(3, false);
    unhide(&mut env, &ocr);
    let again = after(t0, r.next_client.max(r.next_live));
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, lost, again);
    assert_eq!(looks(&env), before + 1, "{}", this_game(&dir));
    assert!(r.game.tracker.cards_up());
    // The click 3 s on is the pick.
    tick_until(&mut r, &mut env, t0, again, again + 3_000);
    let picked = pick_at(&mut r, &mut env, &ocr, t0, again + 3_000, 0);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    // A new game from level 1 still waits 5 s after its level 3.
    env.session("EndOfGame", 2400, 77);
    tick_until(&mut r, &mut env, t0, picked, picked + 4_000);
    env.build(1, false);
    let mut at = picked + 4_000;
    for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
        env.session(phase, 2400, id);
        tick_until(&mut r, &mut env, t0, at, at + 4_000);
        at += 4_000;
    }
    assert_eq!(r.games(), 2);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, at, level3 + 6_000);
    assert_eq!(looks.first(), Some(&(level3 + 5_000)), "{looks:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_augur_started_mid_game_looks_5_s_then_each_death_whole() {
    let dir = logs_dir("triggers-late-9");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Started at level 9 with no pick recorded: two owed, so every death is looked at whole.
    game_from(&mut r, &mut env, t0, 9);
    assert_eq!(looks(&env), 1, "a look in the first pass");
    let looks = looks_until(&mut r, &mut env, t0, 0, 20_000);
    assert_eq!(looks, every(500, 5_000, 500), "a pick level's 5 s, then none alive");
    assert_eq!(r.owed(9), 2);
    let mut at = 20_000;
    for death in 1..=2 {
        env.build(9, true);
        let died = next_live(&r, t0);
        let mut looks = looks_until(&mut r, &mut env, t0, at, died + 12_000);
        env.build(9, false);
        let alive = next_live(&r, t0);
        looks.extend(looks_until(&mut r, &mut env, t0, died + 12_000, alive + 10_000));
        assert_eq!(looks, every(died + 1_000, alive, 500), "death {death}");
        at = alive + 10_000;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unknown_pick_counts_and_opens_the_4_s() {
    let dir = logs_dir("triggers-unknown");
    // Two names read, and a click on the card whose name never was: an unknown pick.
    let ocr = Script(std::cell::RefCell::new(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    env.build(3, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    env.screen = Some(capture_of(&screen_with_cards(true)).0);
    tick_at(&mut r, &mut env, t0);
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    tick_at(&mut r, &mut env, ms(t0, 200));
    ocr.0.borrow_mut().clear();
    let picked = close_cards(&mut r, &mut env, t0, 200);
    assert_eq!(r.game.tracker.picks(), &[Pick::Unknown]);
    assert_eq!((r.regular_picks(), r.owed(3)), (1, 0), "it counts");
    let looks = looks_until(&mut r, &mut env, t0, picked, picked + 20_000);
    assert_eq!(looks, every(picked + 500, picked + 4_000, 500));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_count_one_short_still_reads_a_card_at_the_next_death() {
    let dir = logs_dir("triggers-count-short");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // An extra screen right after that pick, picked; level 7 read within 5 s of it counts it for level 7, though
    // level 7's own screen is still to come: one short.
    let extra =
        up_and_picked(&mut r, &mut env, &ocr, t0, (first, first + 1_000), &["Blade Waltz", "Mystic Punch"]);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    assert!(level7 < extra + 5_000, "{extra} {level7}");
    tick_until(&mut r, &mut env, t0, extra, level7 + 6_000);
    assert_eq!((levels(&r), r.owed(7)), (vec![true, true], 0));
    // Level 7's screen up alive with nothing owed: not looked at. The next death's check reads it.
    cards(&mut env, &ocr, &["Sneakerhead", "Symphony of War"]);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, level7 + 6_000, level7 + 30_000);
    assert_eq!(looks(&env), before, "alive, nothing owed");
    env.build(7, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, level7 + 30_000, died + 1_000);
    assert!(r.game.tracker.cards_up(), "read at the death's first look");
    pick_at(&mut r, &mut env, &ocr, t0, died + 1_000, 0);
    assert_eq!(r.game.tracker.known(), vec![3, 4, 2], "its pick recorded");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_answer_without_your_entry_mid_death_can_t_tell_and_the_next_dead_answer_is_a_new_death() {
    let dir = logs_dir("triggers-no-entry-dead");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, picked, picked + 6_000);
    env.build(3, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, picked + 6_000, died + 10_000);
    // Past the death's check, an answer without your entry: that pass can't tell, and looks.
    no_entry(&mut env, 3);
    let missing = next_live(&r, t0);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, died + 10_000, missing);
    let now = ms(t0, missing);
    assert_eq!((r.dead(now), looks(&env)), (None, before + 1));
    assert_eq!(r.scan_for(3, now), Some(ScanFor::By(Trigger::CantTell)), "nothing owed: at the heartbeat");
    assert_eq!(r.game.triggers.holds(now, 1, r.dead(now)), Some(Trigger::DeathOwed), "owed: at once");
    // The next answer with your entry says dead: a new death, looked at from 1 s on.
    env.build(3, true);
    let dead = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, missing, dead + 10_000);
    let want: Vec<u64> =
        [missing + 1_500].into_iter().chain(every(dead + 1_000, dead + 6_000, 500)).collect();
    assert_eq!(looks, want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_past_the_watch_get_a_look_at_a_click_within_the_click_check() {
    let dir = logs_dir("triggers-hidden-click");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, hidden with no click, nothing owed: past the watch, a look each 1.5 s.
    let names = ["Blade Waltz", "Mystic Punch"];
    cards(&mut env, &ocr, &names);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    assert!(r.game.tracker.hidden());
    let (asked, looks) = passes_until(&mut r, &mut env, t0, hidden, hidden + 30_000);
    let past: Vec<u64> = looks.into_iter().filter(|at| *at >= hidden + 20_000).collect();
    assert_eq!(past, every(hidden + 20_000, hidden + 30_001, 1_500), "past the watch");
    let checks: Vec<u64> = asked.into_iter().filter(|at| *at > hidden + 21_000).collect();
    assert_eq!(gaps(&checks), vec![50; checks.len() - 1], "the click check between them");
    // The cards back and clicked: the click brings a look at the next check, before the next of those.
    cards(&mut env, &ocr, &names);
    click_card(&mut env, CLIENT, 1);
    let looks = looks_until(&mut r, &mut env, t0, hidden + 30_050, hidden + 31_000);
    assert_eq!(looks.first(), Some(&(hidden + 30_050)), "{looks:?}");
    assert!(this_game(&dir).contains("Clicked card 2"), "{}", this_game(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_past_the_watch_with_a_pick_owed_are_looked_at_each_half_second_for_2_min() {
    let dir = logs_dir("triggers-hidden-owed");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    // Level 7's cards, alive, shown and hidden with no click: the cards' pace in the watch, then each half
    // second while the pick is owed.
    env.build(7, false);
    let level7 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, level7);
    let names = ["Blade Waltz", "Mystic Punch"];
    cards(&mut env, &ocr, &names);
    let up = read_by(&mut r, &mut env, t0, level7, level7 + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let looks = looks_until(&mut r, &mut env, t0, hidden, hidden + 60_000);
    let (watch, past): (Vec<u64>, Vec<u64>) = looks.into_iter().partition(|at| *at < hidden + 20_000);
    assert_eq!(watch, every(hidden + 200, hidden + 20_000, 200), "the watch");
    assert_eq!(past, every(hidden + 20_000, hidden + 60_001, 500), "past it");
    // Back at 60 s with no click: read within half a second, and the hide is over.
    cards(&mut env, &ocr, &names);
    tick_until(&mut r, &mut env, t0, hidden + 60_000, hidden + 60_500);
    assert!(r.game.tracker.cards_up());
    let now = ms(t0, hidden + 60_500);
    assert_ne!(r.game.triggers.holds(now, r.owed(7), r.dead(now)), Some(Trigger::Hidden));
    // Hidden again and left so: 2 min of looks from the watch's end, then none of its own.
    let hidden = hide(&mut r, &mut env, &ocr, t0, hidden + 60_500);
    let looks = looks_until(&mut r, &mut env, t0, hidden, hidden + 200_000);
    let past: Vec<u64> = looks.into_iter().filter(|at| *at >= hidden + 20_000).collect();
    assert_eq!(past, every(hidden + 20_000, hidden + 140_000, 500));
    // With nothing owed, a look each 1.5 s through the same 2 min (the test before), then none.
    assert_eq!(r.game.triggers.holds(ms(t0, hidden + 60_000), 0, Some(false)), Some(Trigger::HiddenSlow));
    assert_eq!(r.game.triggers.holds(ms(t0, hidden + 140_000), 0, Some(false)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hidden_cards_back_past_the_watch_with_nothing_owed_are_read_before_the_click_that_picks_them() {
    let dir = logs_dir("triggers-hidden-back");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A second screen, read and hidden with no click, nothing owed: past the watch, a look each 1.5 s.
    let names = ["Blade Waltz", "Mystic Punch"];
    cards(&mut env, &ocr, &names);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let looks = looks_until(&mut r, &mut env, t0, hidden, hidden + 40_000);
    let past: Vec<u64> = looks.into_iter().filter(|at| *at >= hidden + 20_000).collect();
    assert_eq!(past, every(hidden + 20_000, hidden + 40_000, 1_500));
    // Back 40 s on with no click: read by the next of those looks, as the same screen.
    cards(&mut env, &ocr, &names);
    assert_eq!(read_by(&mut r, &mut env, t0, hidden + 40_000, hidden + 41_000), hidden + 41_000);
    let game = this_game(&dir);
    assert!(game.contains("The same cards are back") && !game.contains("that close wasn't a pick"), "{game}");
    // Card 2 clicked with them in view, then closed: Mystic Punch is the pick.
    pick_at(&mut r, &mut env, &ocr, t0, hidden + 41_000, 1);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3), Pick::Known(1)]);
    let game = this_game(&dir);
    assert!(game.lines().any(|l| l.ends_with(" Picked Mystic Punch")), "{game}");
    assert!(!game.contains("made while they were out of view"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hook_windows_drops_past_the_hidden_cards_looks_is_started_again_with_no_look_and_hears_their_pick() {
    let dir = logs_dir("triggers-hidden-hook-dropped");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A second screen, read and hidden with no click, nothing owed: past the watch, 2 min of looks, then none.
    let names = ["Blade Waltz", "Mystic Punch"];
    cards(&mut env, &ocr, &names);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let seen = looks_until(&mut r, &mut env, t0, hidden, hidden + 150_000);
    let past: Vec<u64> = seen.into_iter().filter(|at| *at >= hidden + 20_000).collect();
    assert_eq!(past, every(hidden + 20_000, hidden + 140_000, 1_500));
    assert!(r.game.tracker.hidden() && r.listening, "still hidden, the hook on");
    // Windows drops the hook: it counts nothing while the mouse moves. Started again with no look, once.
    let (before, starts) = (looks(&env), env.hook_starts);
    (env.mouse_moving, env.hook_deaf) = (true, true);
    tick_until(&mut r, &mut env, t0, hidden + 150_000, hidden + 151_000);
    assert_eq!(looks(&env), before, "no look");
    assert_eq!((env.hook_starts, r.game.hook_restarts), (starts + 1, 1), "started again");
    let game = this_game(&dir);
    let restarted = "The mouse hook heard nothing while the mouse moved, so it was started again";
    assert_eq!(game.matches(restarted).count(), 1, "{game}");
    // The cards back and card 2 clicked: the click brings a look, and once they close it is the pick.
    cards(&mut env, &ocr, &names);
    click_card(&mut env, CLIENT, 1);
    let clicked = tick_until_look(&mut r, &mut env, t0, hidden + 151_000, hidden + 152_000);
    ocr.0.borrow_mut().clear();
    close_cards(&mut r, &mut env, t0, clicked);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3), Pick::Known(1)], "{}", this_game(&dir));
    let game = this_game(&dir);
    assert!(game.lines().any(|l| l.ends_with(" Picked Mystic Punch")), "{game}");
    // The same screen in another game, the hook dropped inside those 2 min, between two of their looks: started
    // again before the next.
    let between = logs_dir("triggers-hidden-hook-dropped-between");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let mut r = Runner::new(&ocr, pack(), &between, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    cards(&mut env, &ocr, &names);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    let hidden = hide(&mut r, &mut env, &ocr, t0, up);
    let seen = looks_until(&mut r, &mut env, t0, hidden, hidden + 23_100);
    assert_eq!(seen.last(), Some(&(hidden + 23_000)), "a look 0.1 s before");
    let (before, starts) = (looks(&env), env.hook_starts);
    (env.mouse_moving, env.hook_deaf) = (true, true);
    tick_until(&mut r, &mut env, t0, hidden + 23_100, hidden + 24_400);
    assert_eq!((looks(&env), env.hook_starts), (before, starts + 1), "started again before the next look");
    let _ = std::fs::remove_dir_all(&between);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hide_settled_at_the_watch_s_end_gets_no_slow_looks() {
    let dir = logs_dir("triggers-hidden-settled");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    // A screen right after that pick, nothing owed: one look without it, then card 1 clicked as it goes.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    let up = read_by(&mut r, &mut env, t0, first, first + 1_000);
    ocr.0.borrow_mut().clear();
    env.screen = Some(screen_of(&env, false));
    let away = tick_until_look(&mut r, &mut env, t0, up, up + 1_000);
    click_card(&mut env, CLIENT, 0);
    let gone = close_cards(&mut r, &mut env, t0, away);
    let hidden = after(t0, r.game.hidden_at.expect("hidden"));
    let game = this_game(&dir);
    assert!(
        game.contains("Cards hidden right after a click on card 1: that's the pick unless they come back"),
        "{game}"
    );
    // At the watch's end that click is the pick, and its cards close with it.
    tick_until(&mut r, &mut env, t0, gone, hidden + 20_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3), Pick::Known(4)], "{}", this_game(&dir));
    assert!(this_game(&dir).contains("Picked Blade Waltz (clicked as the cards went out of view)"));
    assert!(!r.game.tracker.hidden() && !env.listening, "closed, the hook off");
    // The pick's 4 s, then no look of its own through the 2 min past the watch.
    let looks = looks_until(&mut r, &mut env, t0, hidden + 20_000, hidden + 140_000);
    assert_eq!(looks, every(hidden + 20_500, hidden + 24_000, 500));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hide_settled_with_a_pick_owed_gets_no_looks_hook_or_click_check_to_the_next_screen() {
    let dir = logs_dir("triggers-hidden-settled-owed");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    // Level 7 alive, in base with its cards up: read in the pass that learns it. 3 s on, one look without
    // them, then card 1 clicked as they go.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, level7 + 3_000);
    assert!(r.game.tracker.cards_up() && r.owed(7) == 1);
    ocr.0.borrow_mut().clear();
    env.screen = Some(screen_of(&env, false));
    let away = tick_until_look(&mut r, &mut env, t0, level7 + 3_000, level7 + 4_000);
    click_card(&mut env, CLIENT, 0);
    let gone = close_cards(&mut r, &mut env, t0, away);
    let hidden = after(t0, r.game.hidden_at.expect("hidden"));
    let game = this_game(&dir);
    assert!(
        game.contains("Cards hidden right after a click on card 1: that's the pick unless they come back"),
        "{game}"
    );
    // At the watch's end the hidden cards' look, level 7's pick owed, settles it: that click is the pick,
    // nothing is owed, and its cards close with it.
    tick_until(&mut r, &mut env, t0, gone, hidden + 20_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3), Pick::Known(4)], "{}", this_game(&dir));
    assert!(this_game(&dir).contains("Picked Blade Waltz (clicked as the cards went out of view)"));
    // Nothing is owed, and the cards closed with that pick: the hook is off from here.
    assert_eq!(r.owed(7), 0);
    let starts = env.hook_starts;
    // To the next screen: level 8 alive, a death with nothing owed (each lasts 20 s), levels 9 and 10 alive,
    // another such death, level 11 alive (a pick owed again), then a death with that pick owed.
    let mut passes = Vec::new();
    let mut looks = looks_noting(&mut r, &mut env, t0, hidden + 20_000, hidden + 52_000, &mut passes);
    env.build(8, false);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 52_000, hidden + 66_000, &mut passes));
    env.build(8, true);
    let died = next_live(&r, t0);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 66_000, died + 20_000, &mut passes));
    env.build(8, false);
    looks.extend(looks_noting(&mut r, &mut env, t0, died + 20_000, hidden + 118_000, &mut passes));
    env.build(9, false);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 118_000, hidden + 176_000, &mut passes));
    env.build(10, false);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 176_000, hidden + 192_000, &mut passes));
    env.build(10, true);
    let died2 = next_live(&r, t0);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 192_000, died2 + 20_000, &mut passes));
    env.build(10, false);
    looks.extend(looks_noting(&mut r, &mut env, t0, died2 + 20_000, hidden + 243_000, &mut passes));
    env.build(11, false);
    let level11 = next_live(&r, t0);
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 243_000, hidden + 285_000, &mut passes));
    env.build(11, true);
    let died3 = next_live(&r, t0);
    // The next screen 2 s after that death is learned, still dead.
    looks.extend(looks_noting(&mut r, &mut env, t0, hidden + 285_000, died3 + 1_600, &mut passes));
    cards(&mut env, &ocr, &["Sneakerhead", "Symphony of War"]);
    looks.extend(looks_until(&mut r, &mut env, t0, died3 + 1_600, died3 + 2_000));
    let want = [
        every(hidden + 20_500, hidden + 24_000, 500),
        every(died + 1_000, died + 6_000, 500),
        every(died2 + 1_000, died2 + 6_000, 500),
        every(level11, level11 + 5_000, 500),
        every(died3 + 1_000, died3 + 2_001, 500),
    ]
    .concat();
    assert_eq!(looks, want, "the pick's 4 s, each death's check, level 11's 5 s, the death with it owed");
    // From the settle to the next screen: no hook and no click check (it would come 50 ms apart), only the polls
    // (each half second dead, their 0.5 to 2 s grid alive), the triggers' looks, and a pass repeated at each of
    // this test's segment ends. Measured 308 passes; plus 20 %. With the click check, before this fix, 5,028.
    // (Each segment ends on the half-second grid, so its repeated pass is 0 ms from the one before: an end
    // moved off the grid would show here as a gap under half a second.)
    let span: Vec<(u64, bool)> =
        passes.iter().copied().filter(|(at, _)| *at > hidden + 20_000 && *at < died3 + 1_600).collect();
    println!("settled hide to the next screen: {} passes", span.len());
    assert!(span.iter().all(|(_, hooked)| !hooked), "the hook off from the settle to the next screen");
    let times: Vec<u64> = span.iter().map(|(at, _)| *at).collect();
    let checks: Vec<u64> = gaps(&times).into_iter().filter(|gap| *gap > 0 && *gap < 500).collect();
    assert!(checks.is_empty(), "passes closer than half a second, as the click check's: {checks:?}");
    const SETTLED_PASSES: usize = 370;
    assert!(span.len() <= SETTLED_PASSES, "{} passes", span.len());
    // Read at that look: its cards up, and the hook back on for them.
    let game = this_game(&dir);
    assert!(game.contains("Cards: B Sneakerhead | few games Symphony of War"), "{game}");
    assert!(r.game.tracker.cards_up() && !r.game.tracker.hidden() && env.listening);
    assert_eq!(env.hook_starts, starts + 1, "started once more, for the next screen");
    env.session("EndOfGame", 2400, 77);
    let end = after(t0, r.next_session);
    tick_until(&mut r, &mut env, t0, died3 + 2_000, end);
    assert!(r.watcher.game().is_none(), "the game ended");
    let game = this_game(&dir);
    let line = game.lines().find_map(|l| l.split_once("Card reader in ")).map_or("", |(_, line)| line);
    // The hide lasted the watch: it ended at its settle, not at the next screen 4.5 min on.
    assert!(game.contains("Cards hidden: 1 time, 20 s in all, the longest 20 s"), "{game}");
    // Hidden cards 1: the look at the watch's end, level 7's pick owed until it settled; no pick owed: 0.
    assert!(
        line.contains(
            "; pick level 11, cards 1× after 0 s; death with a pick owed 3, cards 1× after 2 s; after a pick \
             14; level-up while dead 0; after a missed look 0; hidden cards 1; death check 20; hidden cards \
             with no pick owed 0; "
        ),
        "{game}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_spent_with_league_behind_is_looked_at_when_league_is_back_and_its_pick_is_recorded() {
    let dir = logs_dir("triggers-missed-behind");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, level7 + 6_000);
    assert_eq!(r.owed(7), 1);
    // The whole death with League behind, level 7's cards up.
    env.window = Some(Window { rect: CLIENT, foreground: false });
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    env.build(7, true);
    let died = next_live(&r, t0);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, level7 + 6_000, died + 10_000);
    env.build(7, false);
    tick_until(&mut r, &mut env, t0, died + 10_000, died + 15_000);
    assert_eq!(looks(&env), before, "League behind: no capture");
    // League in front alive, past the death's triggers: the missed look holds, and that pass reads the cards.
    env.window = Some(Window { rect: CLIENT, foreground: true });
    let front = died + 15_500;
    assert_eq!(r.scan_for(7, ms(t0, front)), Some(ScanFor::By(Trigger::Missed)));
    tick_until(&mut r, &mut env, t0, died + 15_000, front);
    assert!(r.game.tracker.cards_up(), "read at the first pass with League in front");
    let picked = pick_at(&mut r, &mut env, &ocr, t0, front, 0);
    assert_eq!(r.game.tracker.known(), vec![3, 4], "the click is the pick");
    let looks = looks_until(&mut r, &mut env, t0, picked, front + 20_000);
    assert_eq!(looks, every(picked + 500, front + 5_000, 500), "5 s from League's return, then none");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cards_up_through_fullscreen_are_read_at_the_first_pass_in_borderless_whatever_the_count() {
    let dir = logs_dir("triggers-missed-fullscreen");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    // In Fullscreen, nothing owed, a death with cards up: its check holds, and makes no capture.
    r.fullscreen = true;
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    env.build(3, true);
    let died = next_live(&r, t0);
    let before = looks(&env);
    tick_until(&mut r, &mut env, t0, first + 6_000, died + 8_000);
    env.build(3, false);
    let alive = next_live(&r, t0);
    // Alive with the missed look waiting: the passes come with the polls (the Live Client's, the session's).
    let (asked, _) = passes_until(&mut r, &mut env, t0, died + 8_000, died + 20_000);
    let polls = |at: &u64| at.is_multiple_of(2_000) || (at - alive).is_multiple_of(2_000);
    let alive_asked: Vec<u64> = asked.into_iter().filter(|at| *at > alive).collect();
    assert!(alive_asked.iter().all(polls), "the polls only: {alive_asked:?}");
    assert_eq!(looks(&env), before, "no capture in Fullscreen");
    // Borderless at the settings' next read, later than the death's triggers: that pass looks.
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    let borderless = after(t0, r.next_settings);
    assert!(borderless > died + 6_000);
    assert_eq!(r.scan_for(3, ms(t0, borderless)), Some(ScanFor::By(Trigger::Missed)));
    tick_until(&mut r, &mut env, t0, died + 20_000, borderless);
    assert!(!r.fullscreen && r.game.tracker.cards_up(), "read in the pass that reads Borderless");
    let picked = pick_at(&mut r, &mut env, &ocr, t0, borderless, 0);
    let looks = looks_until(&mut r, &mut env, t0, picked, borderless + 20_000);
    assert_eq!(looks, every(picked + 500, borderless + 5_000, 500), "5 s from it, then none");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn captures_failing_through_a_death_look_on_once_they_work() {
    let dir = logs_dir("triggers-missed-capture");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    // The captures fail from before a death with nothing owed: each half second, then the heartbeat's pace once
    // they've failed for 5 s.
    env.screen = None;
    env.build(3, true);
    let died = next_live(&r, t0);
    let mut tries = looks_until(&mut r, &mut env, t0, first + 6_000, died + 8_000);
    env.build(3, false);
    tries.extend(looks_until(&mut r, &mut env, t0, died + 8_000, died + 12_000));
    let want: Vec<u64> = every(died + 1_000, died + 6_001, 500)
        .into_iter()
        .chain(every(died + 7_500, died + 12_001, 1_500))
        .collect();
    assert_eq!(tries, want, "the slowdown kept while they fail");
    // Alive and past the death's triggers, the next try works: 5 s from it, then none.
    env.screen = Some(screen_of(&env, false));
    let looks = looks_until(&mut r, &mut env, t0, died + 12_000, died + 40_000);
    let works = died + 13_500;
    assert_eq!(looks, every(works, works + 5_000, 500));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_augur_started_at_level_4_looks_at_once_and_its_pick_is_recorded() {
    let dir = logs_dir("triggers-late-4");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Augur started at level 4 with the cards up: no wait, the first pass captures and reads them.
    in_mayhem_game(&mut env);
    env.build(4, false);
    env.window = Some(Window { rect: CLIENT, foreground: true });
    unhide(&mut env, &ocr);
    tick_at(&mut r, &mut env, t0);
    assert_eq!(looks(&env), 1);
    assert!(r.game.tracker.cards_up());
    // As the start's: up to 2 min while the pick is owed.
    assert_eq!(r.game.triggers.holds(ms(t0, 119_999), 1, Some(false)), Some(Trigger::Start));
    assert_eq!(r.game.triggers.holds(ms(t0, 120_000), 1, Some(false)), None);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    pick_at(&mut r, &mut env, &ocr, t0, 3_000, 0);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    assert_eq!((levels(&r), r.owed(4)), (vec![true], 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_no_entry_for_you_in_the_answers_a_card_at_a_death_is_read_while_a_pick_is_owed() {
    let dir = logs_dir("triggers-no-entry");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // Level 3's pick with your entry in the answers; from level 7, answers without it.
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    no_entry(&mut env, 7);
    let level7 = next_live(&r, t0);
    let looks = looks_until(&mut r, &mut env, t0, first + 6_000, level7 + 30_000);
    assert_eq!(looks, every(level7, level7 + 30_001, 500), "each half second while owed");
    // A card shown 30 s on: read within half a second, and its pick recorded.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    tick_until(&mut r, &mut env, t0, level7 + 30_000, level7 + 30_500);
    assert!(r.game.tracker.cards_up());
    let picked = pick_at(&mut r, &mut env, &ocr, t0, level7 + 30_500, 0);
    assert_eq!((r.game.tracker.known(), r.owed(7)), (vec![3, 4], 0));
    // Nothing owed: past the pick's 4 s, it can't tell, so a look each 1.5 s.
    let looks = looks_until(&mut r, &mut env, t0, picked, picked + 20_000);
    let past: Vec<u64> = looks.into_iter().filter(|at| *at >= picked + 4_000).collect();
    assert_eq!(past, every(picked + 4_000, picked + 20_001, 1_500));
    // Said once a game, from the first look that couldn't tell.
    assert_eq!(this_game(&dir).matches(CANT_TELL).count(), 1, "{}", this_game(&dir));
    // No death was learned, so the card read while it couldn't tell has no cause to be timed from: the looks
    // past level 7's 5 s, that one's included, count with no cards times.
    let line = &r.game.reader.lines()[1];
    assert!(line.contains("; death with a pick owed 52; "), "{line}");
    // A game whose answers at level 1 have no entry for you, as early in the loading: its looks say nothing.
    let early = logs_dir("triggers-no-entry-1");
    let none = Script(std::cell::RefCell::new(Vec::new()));
    let mut r = Runner::new(&none, pack(), &early, t0);
    let mut env = FakeEnv::default();
    in_mayhem_game(&mut env);
    no_entry(&mut env, 1);
    at_client(&mut env, CLIENT, false);
    assert_eq!(looks_until(&mut r, &mut env, t0, 0, 10_000), every(0, 10_001, 1_500), "at the heartbeat");
    assert!(!this_game(&early).contains("can't tell"), "{}", this_game(&early));
    let _ = std::fs::remove_dir_all(&early);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_death_while_the_live_client_is_quiet_is_looked_at_while_a_pick_is_owed() {
    let dir = logs_dir("triggers-quiet-live");
    let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    // The last answer, alive with level 7's pick owed; then the Live Client fails.
    let answered = level7 + 6_000;
    tick_until(&mut r, &mut env, t0, first + 6_000, answered);
    env.live = None;
    // None while it's fresh, 10 s; the loop wakes as it goes stale. An answer just 10 s old is still fresh,
    // so that's a millisecond past, not the next poll's pass.
    let looks = looks_until(&mut r, &mut env, t0, answered, answered + 15_000);
    assert_eq!(looks, every(answered + 10_001, answered + 15_000, 500), "none while it's fresh, 10 s");
    // A card shown 15 s on is read.
    cards(&mut env, &ocr, &["Blade Waltz", "Mystic Punch"]);
    tick_until(&mut r, &mut env, t0, answered + 15_000, answered + 15_500);
    assert!(r.game.tracker.cards_up());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_game_s_end_logs_the_looks_by_trigger() {
    let dir = logs_dir("triggers-end-line");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default();
    // 4 s of loading: the game is on, and the Live Client doesn't answer yet. Then level 1, and level 3.
    in_mayhem_game(&mut env);
    env.live = None;
    at_client(&mut env, CLIENT, false);
    tick_until(&mut r, &mut env, t0, 0, 3_000);
    env.build(1, false);
    let level1 = next_live(&r, t0);
    assert_eq!(level1, 4_000);
    tick_until(&mut r, &mut env, t0, 3_000, level1);
    env.build(3, false);
    let level3 = next_live(&r, t0);
    // The start's cards at 9 s, read at that look, and picked.
    tick_until(&mut r, &mut env, t0, level1, level3 + 8_600);
    cards(&mut env, &ocr, &["Mystic Punch", "Sneakerhead"]);
    assert_eq!(read_by(&mut r, &mut env, t0, level3 + 8_600, level3 + 9_500), level3 + 9_000);
    let picked = pick_at(&mut r, &mut env, &ocr, t0, level3 + 9_000, 0);
    // Level 7 alive, out of base: its 5 s find nothing.
    tick_until(&mut r, &mut env, t0, picked, picked + 4_000);
    env.build(7, false);
    let level7 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, picked + 4_000, level7 + 5_000);
    // A death with its pick owed: the cards 2 s after it's learned, read at that look, and picked.
    env.build(7, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, level7 + 5_000, died + 1_600);
    cards(&mut env, &ocr, &["Blade Waltz", "Symphony of War"]);
    assert_eq!(read_by(&mut r, &mut env, t0, died + 1_600, died + 2_500), died + 2_000);
    let picked = pick_at(&mut r, &mut env, &ocr, t0, died + 2_000, 0);
    tick_until(&mut r, &mut env, t0, picked, died + 10_000);
    env.build(7, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 10_000, alive + 4_000);
    // A death with nothing owed: its check finds nothing.
    env.build(7, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 4_000, died + 8_000);
    env.build(7, false);
    let alive = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, died + 8_000, alive + 2_000);
    // Level 11 alive, in base with its cards up: read in the pass that learns it, and picked.
    cards(&mut env, &ocr, &["Mystic Punch", "Sneakerhead"]);
    env.build(11, false);
    let level11 = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, alive + 2_000, level11);
    assert!(r.game.tracker.cards_up());
    let picked = pick_at(&mut r, &mut env, &ocr, t0, level11, 0);
    assert_eq!(r.game.tracker.picks().len(), 3);
    // The end at the session's read at 64 s: 60 s with the level known read 1.0 min, where the loading's 4 s
    // more would read 1.1, and the 7 s before the first look less 0.9.
    assert!(picked < 63_000, "{picked}");
    tick_until(&mut r, &mut env, t0, picked, 63_000);
    env.session("EndOfGame", 2400, 77);
    let end = after(t0, r.next_session);
    assert_eq!(end, 64_000);
    tick_until(&mut r, &mut env, t0, 63_000, end);
    assert!(r.watcher.game().is_none(), "the game ended");
    // Each part prints, 0 included, in the triggers' order and then the cards up; one with cards says how
    // many screens it found and how soon after its cause. Level 11's pick came inside the level's 5 s, so
    // its looks after it count for the pick level, which comes first.
    let game = this_game(&dir);
    let line = game.lines().find_map(|l| l.split_once("Card reader in ")).map(|(_, line)| line);
    assert_eq!(
        line,
        Some(
            "1.0 min of game: level 3 9 looks, cards 1× after 9 s; pick level 18, cards 1× after 0 s; death \
             with a pick owed 3, cards 1× after 2 s; after a pick 14; level-up while dead 0; after a missed \
             look 0; hidden cards 0; death check 10; hidden cards with no pick owed 0; can't tell 0; cards \
             up 18"
        ),
        "{game}"
    );
    // The owed death's cards say nothing of a death with nothing owed.
    assert!(!game.contains(NOTHING_OWED), "{game}");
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
    // recorded, but only level 3's counts. It comes at a death, whose check looks.
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    env.build(6, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, died);
    let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
    let at = ocr_up(&mut r, &mut env, &ocr, t0, died, lines);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, at + 200));
    let second = close_cards(&mut r, &mut env, t0, at + 200);
    ocr.0.borrow_mut().clear();
    assert_eq!((r.game.tracker.picks().len(), r.regular_picks()), (2, 1));
    // Level 7 well after that pick (`FAST_WINDOW`), alive: its pick is owed.
    env.build(6, false);
    tick_until(&mut r, &mut env, t0, second, second + 5_500);
    env.build(7, false);
    let learned = next_live(&r, t0);
    assert!(learned > second + 5_500 && learned < second + 8_000, "{second} {learned}");
    tick_until(&mut r, &mut env, t0, second + 5_500, learned + 9_000);
    assert_eq!(r.owed(7), 1);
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
    // Level 7's screen picked while Augur still reads level 6: not due as it's recorded. It comes at a
    // death, whose check looks.
    tick_until(&mut r, &mut env, t0, first, first + 6_000);
    env.build(6, true);
    let died = next_live(&r, t0);
    tick_until(&mut r, &mut env, t0, first + 6_000, died);
    let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
    let at = ocr_up(&mut r, &mut env, &ocr, t0, died, lines);
    env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
    r.tick(&mut env, ms(t0, at + 200));
    let second = close_cards(&mut r, &mut env, t0, at + 200);
    ocr.0.borrow_mut().clear();
    assert_eq!(levels(&r), vec![true, false]);
    // Level 7 read within `FAST_WINDOW` of that pick: it counts for level 7 after all.
    env.build(7, true);
    let learned = next_live(&r, t0);
    assert!(learned < second + 5_000, "{second} {learned}");
    tick_until(&mut r, &mut env, t0, second, learned + 200);
    assert_eq!(levels(&r), vec![true, true]);
    assert_eq!(r.owed(7), 0);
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
    assert_eq!(r.owed(7), 1);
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
        pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        assert_eq!(r.game.tracker.picks().len(), 1);
        // The level 3 pick is still owed after an event's.
        assert_eq!(r.owed(3), usize::from(owed), "event {owed}");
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
    close_cards(&mut r, &mut env, t0, closed + 3_000);
    assert_eq!(levels(&r), vec![true, false, true]);
    assert_eq!(r.owed(9), 0, "both pick levels' picks are in");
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
    close_cards(&mut r, &mut env, t0, closed + 1_000);
    assert_eq!(levels(&r), vec![true, true, false]);
    assert_eq!(r.regular_picks(), 2, "two pick levels, two picks: neither counted twice");
    assert_eq!(r.owed(7), 0);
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
    close_cards(&mut r, &mut env, t0, 1_000);
    assert_eq!((r.game.tracker.picks(), levels(&r)), (&[Pick::Unknown][..], vec![true]));
    assert_eq!(r.owed(12), 2, "two more due");
    let _ = std::fs::remove_dir_all(&dir);
}
