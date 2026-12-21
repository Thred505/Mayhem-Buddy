//! The bench's win rates in a Mayhem champion select: when the game loop shows them over the
//! League client, and the rules that hide them.

use super::*;

/// A client window with a frame of Windows' own around a 1280x720 client area at 500,100.
const FRAMED: ClientWindow = ClientWindow { rect: Rect { x: 492, y: 69, w: 1296, h: 759 }, ..CLIENT_WINDOW };

/// A Mayhem champion select with the bench labels on, on a 1024x576 client: you hold a champion
/// with no spells (99), and Kayle, Zed and Annie are on the bench.
fn on_the_bench<'a>(ocr: &'a FakeOcr, dir: &Path, t0: Instant) -> (Runner<'a>, FakeEnv) {
    let mut r = Runner::new(ocr, bench_pack(), dir, t0).with_spells(spells_of);
    r.swap_styles(styles(), "built in", &[]);
    let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_576), ..FakeEnv::default() };
    env.session("ChampSelect", 2400, 0);
    env.benched(99, &[10, 238, 1]);
    (r, env)
}

fn session_reads(env: &FakeEnv) -> usize {
    env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count()
}

#[test]
fn the_bench_s_win_rates_show_over_the_client_area_after_two_same_reads() {
    let dir = logs_dir("bench-shown");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    assert!(r.overlay().is_empty(), "one read: a swap may be in flight");
    r.tick(&mut env, ms(t0, 500));
    let o = r.overlay();
    assert_eq!(o.client, CLIENT_576.area);
    let slots = bench::slots(CLIENT_576.area);
    let want =
        vec![bench::Label { slot: slots[0], rate: 56.35 }, bench::Label { slot: slots[2], rate: 50.03 }];
    assert_eq!(o.bench, want, "Zed has no number: no label");
    assert!(o.cards.is_empty() && o.combo.is_none());
    assert_eq!(r.lobby(), None, "no spells for your champion: the client was read for the bench");
    // A client with a frame: the labels cover its client area, not its window.
    env.client = Some(FRAMED);
    r.tick(&mut env, ms(t0, 600));
    assert_eq!(r.overlay().client, CLIENT_WINDOW.area);
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Bench labels: ").count(), 1, "{log}");
    assert!(log.contains("Bench labels: shown\n"), "{log}");
    assert!(log.contains("Client area 1024x576 at 448,232\n"), "the client is said for the bench too: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn before_you_hold_a_champion_the_bench_has_no_labels_and_keeps_the_usual_pace() {
    let dir = logs_dir("bench-picking");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    // The opening card pick: no champion in your cell yet, and the client shows the bench's slots
    // empty.
    env.benched(0, &[10, 238, 1]);
    for at in (0..=2000).step_by(250) {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "at {at} ms");
    }
    assert_eq!(session_reads(&env), 3, "once a second: nothing to label yet");
    // You take a card: the same bench three reads in a row, so the labels show at once.
    env.benched(99, &[10, 238, 1]);
    r.tick(&mut env, ms(t0, 3000));
    assert_eq!(r.overlay().bench.len(), 2);
    let log = read_log(&dir, "augur.log");
    let picking = log.find("Bench labels: hidden (before you hold a champion)\n");
    assert!(picking.is_some() && picking < log.find("Bench labels: shown\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_labels_hide_behind_another_window_minimized_mid_swap_and_when_reads_stop() {
    let dir = logs_dir("bench-hidden");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert!(!r.overlay().is_empty());
    env.client = Some(ClientWindow { foreground: false, ..CLIENT_576 });
    r.tick(&mut env, ms(t0, 600));
    assert!(r.overlay().is_empty(), "behind another window");
    env.client = Some(ClientWindow { minimized: true, ..CLIENT_576 });
    r.tick(&mut env, ms(t0, 700));
    assert!(r.overlay().is_empty(), "minimized");
    env.client = Some(CLIENT_576);
    r.tick(&mut env, ms(t0, 800));
    assert!(!r.overlay().is_empty(), "back in front");
    // A swap as the client makes one: you take Kayle from slot 0, and your 99 goes into her slot.
    // The new bench waits for a second read.
    env.benched(10, &[99, 238, 1]);
    r.tick(&mut env, ms(t0, 1100));
    assert!(r.overlay().is_empty(), "the bench just changed");
    r.tick(&mut env, ms(t0, 1500));
    assert_eq!(r.overlay().bench.len(), 1, "Annie's; 99 and Zed have no number");
    // Champion select stops answering: the last bench goes stale.
    env.timed_out.push(riot::CHAMP_SELECT.into());
    let before = session_reads(&env);
    for at in [2000, 2500, 3000, 3500] {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(session_reads(&env) - before, 2, "an unanswered read waits LOBBY_EVERY");
    assert!(!r.overlay().is_empty(), "two seconds since the last answer");
    r.tick(&mut env, ms(t0, 4100));
    assert!(r.overlay().is_empty(), "stale");
    let log = read_log(&dir, "augur.log");
    for why in ["client behind another window", "client minimized", "champion select not answering"] {
        assert!(log.contains(&format!("Bench labels: hidden ({why})\n")), "{why}: {log}");
    }
    assert!(!log.contains("bench changing"), "a swap in flight says nothing: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_labels_follow_a_moved_client_at_the_next_pass() {
    let dir = logs_dir("bench-moved");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    let big = Rect { x: 0, y: 0, w: 1280, h: 720 };
    env.client = Some(ClientWindow { rect: big, area: big, ..CLIENT_576 });
    r.tick(&mut env, ms(t0, 600));
    let o = r.overlay();
    assert_eq!(o.client, big);
    assert_eq!(o.bench[0].slot, bench::slots(big)[0], "the slots of the new size");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_full_bench_of_ten_at_1024x576_keeps_each_label_on_its_own_portrait_through_a_swap() {
    // A bench of ten, then a teammate takes the champion in
    // slot 3 and theirs goes into it. Kayle and Annie are the two with numbers here.
    let dir = logs_dir("bench-ten");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    let slots = bench::slots(CLIENT_576.area);
    let ten = [131, 105, 805, 10, 32, 83, 84, 31, 78, 1];
    env.benched(99, &ten);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    let (kayle, annie) =
        (bench::Label { slot: slots[3], rate: 56.35 }, bench::Label { slot: slots[9], rate: 50.03 });
    assert_eq!(r.overlay().bench, vec![kayle, annie], "the 4th portrait and the 10th");
    // Kayle is taken from slot 3; the taker's Nasus (75) goes into it.
    let mut swapped = ten;
    swapped[3] = 75;
    env.benched(99, &swapped);
    r.tick(&mut env, ms(t0, 1000));
    assert!(r.overlay().is_empty(), "the bench just changed");
    r.tick(&mut env, ms(t0, 1500));
    assert_eq!(r.overlay().bench, vec![annie], "Annie still on the 10th");
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Bench: ? (131), ? (105), ? (805), Kayle (10), ? (32), "), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_champion_select_starts_from_an_empty_bench_with_none_of_the_last_one_s_labels() {
    // A dodge: champion select ends, the next starts at
    // "Bench: empty", and its card phase lists a bench before you hold a champion.
    let dir = logs_dir("bench-dodge");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(r.overlay().bench.len(), 2);
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 2000));
    assert!(r.overlay().is_empty(), "out of champion select");
    env.session("ChampSelect", 2400, 0);
    env.benched(0, &[]);
    r.tick(&mut env, ms(t0, 4000));
    assert!(r.overlay().is_empty(), "a new champion select, an empty bench");
    env.benched(0, &[1]);
    for at in [5000, 6000] {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "at {at} ms: a bench, but no champion held yet");
    }
    // You take a card; the bench grows on the right.
    env.benched(99, &[1, 238, 10]);
    r.tick(&mut env, ms(t0, 7000));
    assert!(r.overlay().is_empty(), "the bench just changed");
    r.tick(&mut env, ms(t0, 7500));
    let slots = bench::slots(CLIENT_576.area);
    let want =
        vec![bench::Label { slot: slots[0], rate: 50.03 }, bench::Label { slot: slots[2], rate: 56.35 }];
    assert_eq!(r.overlay().bench, want, "the new bench's places, nothing of the last one's");
    let log = read_log(&dir, "augur.log");
    let new = log.rfind("Bench: empty\n").expect("the new champion select's first bench line");
    assert!(log[new..].contains("Bench labels: hidden (before you hold a champion)\n"), "{log}");
    assert_eq!(log.matches("Bench labels: shown\n").count(), 2, "one per champion select: {log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_champion_select_starts_before_you_hold_a_champion_even_when_its_first_read_fails() {
    let dir = logs_dir("bench-forgotten");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(r.overlay().bench.len(), 2);
    assert!(r.spells_champion.is_some(), "holding a champion");
    // The client leaves champion select; the champion held goes with it.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 2000));
    assert!(r.overlay().is_empty(), "out of champion select");
    assert!(r.spells_champion.is_none(), "nothing held once champion select is over");
    // The next champion select's first read doesn't answer.
    env.session("ChampSelect", 2400, 0);
    env.timed_out.push(riot::CHAMP_SELECT.into());
    r.tick(&mut env, ms(t0, 4000));
    assert!(r.overlay().is_empty());
    let log = read_log(&dir, "augur.log");
    let new = log.rfind("Bench labels: shown\n").expect("the first champion select's labels");
    let after = &log[new..];
    let first = after.lines().skip(1).find(|l| l.contains("Bench labels:"));
    assert!(first.is_some_and(|l| l.ends_with("Bench labels: hidden (before you hold a champion)")), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_area_that_isn_t_16_9_or_is_too_small_or_is_out_of_its_window_gets_no_labels() {
    let dir = logs_dir("bench-shape");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    let framed = Rect { x: 508, y: 131, w: 1264, h: 681 };
    let small = Rect { x: 0, y: 0, w: 896, h: 504 };
    for (k, area) in [framed, small].into_iter().enumerate() {
        // The window is the area itself, so only the shape is tested here.
        env.client = Some(ClientWindow { rect: area, area, ..CLIENT_576 });
        for at in [0, 500] {
            r.tick(&mut env, ms(t0, k as u64 * 1000 + at));
            assert!(r.overlay().is_empty(), "{area:?}");
        }
    }
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Bench labels: hidden (client area not 16:9 or too small)\n").count(), 1, "{log}");
    // A client Windows scales for DPI: its 1024x576 area in a window drawn half as big again.
    let scaled = Rect { w: 1536, h: 864, ..CLIENT_576.rect };
    env.client = Some(ClientWindow { rect: scaled, ..CLIENT_576 });
    for at in [2000, 2500] {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "at {at} ms");
    }
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Bench labels: hidden (client area doesn't match its window)\n"), "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_that_can_t_be_labelled_keeps_the_usual_pace_until_it_can() {
    let dir = logs_dir("bench-pace-shape");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    let reads = |env: &FakeEnv, from: usize| session_reads(env) - from;
    // Not 16:9: never labelled, so no faster reads than without labels.
    let odd = Rect { x: 508, y: 131, w: 1264, h: 681 };
    env.client = Some(ClientWindow { rect: odd, area: odd, ..CLIENT_576 });
    for at in (0..=3000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "at {at} ms");
    }
    assert_eq!(reads(&env, 0), 4, "once a second: 0, 1000, 2000, 3000");
    // Resized to 16:9, in a frame of Windows' own: labelled at once, and read 300 ms after the last
    // read (3000), not a second.
    env.client = Some(FRAMED);
    let at_3000 = session_reads(&env);
    r.tick(&mut env, ms(t0, 3100));
    assert_eq!(r.overlay().bench.len(), 2, "labelled at once");
    for at in (3200..=5000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert_eq!(r.overlay().bench.len(), 2);
    assert_eq!(reads(&env, at_3000), 6, "every 300 ms: 3300, 3600, 3900, 4200, 4500, 4800");
    // A client Windows scales for DPI (its area in a window half as big again): slow again.
    env.client = Some(ClientWindow { rect: Rect { w: 1536, h: 864, ..CLIENT_576.rect }, ..CLIENT_576 });
    let at_5000 = session_reads(&env);
    for at in (5100..=8000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert!(r.overlay().is_empty());
    assert_eq!(reads(&env, at_5000), 3, "5100 (still fast from 4800), then 6100, 7100");
    // No client window at all: nothing to label, so the usual pace too.
    env.client = None;
    let at_8000 = session_reads(&env);
    for at in (8100..=11000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
    }
    assert!(r.overlay().is_empty());
    assert_eq!(reads(&env, at_8000), 3, "8100, 9100, 10100");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_client_back_from_minimized_is_read_at_the_bench_pace_at_once() {
    let dir = logs_dir("bench-pace-restore");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 300));
    assert_eq!(r.overlay().bench.len(), 2);
    // Minimized, as Windows gives it: no client area. Nothing to label, so the usual pace.
    env.client = Some(ClientWindow { minimized: true, area: Rect::default(), ..CLIENT_576 });
    let at_300 = session_reads(&env);
    for at in (400..=2700).step_by(100) {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "at {at} ms");
    }
    assert_eq!(session_reads(&env) - at_300, 3, "600, then once a second: 1600, 2600");
    // Restored: the last read (2600) is fresh, so the labels show at once, and the next read comes
    // 300 ms after it, not at 3600, so a swap made meanwhile shows within the bench's pace.
    env.client = Some(CLIENT_576);
    r.tick(&mut env, ms(t0, 2800));
    assert_eq!(r.overlay().bench.len(), 2);
    let at_2800 = session_reads(&env);
    r.tick(&mut env, ms(t0, 2900));
    assert_eq!(session_reads(&env) - at_2800, 1, "read at 2900");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_champion_select_session_takes_the_labels_away() {
    let dir = logs_dir("bench-404-labels");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert!(!r.overlay().is_empty());
    env.lcu.insert(riot::CHAMP_SELECT.into(), (404, String::new()));
    r.tick(&mut env, ms(t0, 1000));
    assert!(r.overlay().is_empty());
    assert!(read_log(&dir, "augur.log").contains("Bench labels: hidden (no bench)\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_labels_stay_off_with_the_gate_off_and_outside_mayhem() {
    let ocr = three_cards();
    let t0 = Instant::now();
    let dir = logs_dir("bench-gate-off");
    let (r, mut env) = on_the_bench(&ocr, &dir, t0);
    let mut r = r.with_bench_gate(false);
    for at in [0, 1000, 2000] {
        r.tick(&mut env, ms(t0, at));
        assert!(r.overlay().is_empty(), "gate off at {at} ms");
    }
    assert!(!read_log(&dir, "augur.log").contains("Bench labels:"), "nothing said with the gate off");
    assert_eq!(session_reads(&env), 3, "once a second with the gate off");
    let _ = std::fs::remove_dir_all(&dir);
    // Another ARAM queue: the session isn't even read.
    let dir = logs_dir("bench-other-queue");
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    env.session("ChampSelect", 450, 0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 1000));
    assert!(r.overlay().is_empty());
    assert_eq!(session_reads(&env), 0, "{:?}", env.asked);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn label_lines_stop_at_forty_a_champion_select_then_say_so() {
    let dir = logs_dir("bench-label-cap");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    // Alt-tab, fifty times over.
    for k in 0..100u64 {
        env.client = Some(ClientWindow { foreground: k % 2 == 1, ..CLIENT_576 });
        r.tick(&mut env, ms(t0, 600 + k * 100));
    }
    let log = read_log(&dir, "augur.log");
    assert_eq!(log.matches("Bench labels: ").count(), 41, "{log}");
    let stop = "Bench labels: changing too often; no more label lines this champion select\n";
    assert_eq!(log.matches(stop).count(), 1);
    // The next champion select has its own forty: leaving reset the count.
    env.session("Lobby", 2400, 0);
    r.tick(&mut env, ms(t0, 12_000));
    env.session("ChampSelect", 2400, 0);
    r.tick(&mut env, ms(t0, 14_000));
    assert!(r.overlay().is_empty(), "a new champion select's first read: its bench waits a read");
    r.tick(&mut env, ms(t0, 14_500));
    assert_eq!(read_log(&dir, "augur.log").matches("Bench labels: ").count(), 42);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_game_s_start_takes_the_overlay_from_the_bench_to_the_game_s_marks() {
    use augur_ui::shell::{Cover, overlay_cover};
    let dir = logs_dir("bench-hand-back");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(overlay_cover(&r.overlay()), Cover::Bench(CLIENT_576.area));
    // The game loads: champion select ends, and the game's tracker (dead, no cards) takes over at
    // the next gameflow read.
    overlay_game(&mut r, &mut env, false, true);
    let mut covers = Vec::new();
    for at in (1000..=4000).step_by(100) {
        r.tick(&mut env, ms(t0, at));
        covers.push(overlay_cover(&r.overlay()));
    }
    assert_eq!(covers.last(), Some(&Cover::Marks(CLIENT)), "{covers:?}");
    let first = covers.iter().position(|c| matches!(c, Cover::Marks(_))).unwrap();
    assert!(
        covers[first..].iter().all(|c| *c == Cover::Marks(CLIENT)),
        "no bench after the hand-over: {covers:?}"
    );
    let o = r.overlay();
    assert!(o.bench.is_empty() && o.combo.is_some(), "{o:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_data_can_turn_the_bench_labels_off_and_a_file_without_the_flag_turns_them_back_on() {
    let dir = logs_dir("bench-switch");
    let ocr = three_cards();
    let t0 = Instant::now();
    let (mut r, mut env) = on_the_bench(&ocr, &dir, t0);
    r.tick(&mut env, t0);
    r.tick(&mut env, ms(t0, 500));
    assert_eq!(r.overlay().bench.len(), 2, "no flag: on");
    // The startup refresh brings card reasons that turn them off.
    r.swap_reasons(Reasons { bench_labels: Some(false), ..Reasons::default() }, "refresh: Updated");
    r.tick(&mut env, ms(t0, 1000));
    assert!(r.overlay().is_empty(), "turned off in the data");
    assert!(r.client.is_none(), "the client window isn't read while switched off");
    let reads = session_reads(&env);
    r.tick(&mut env, ms(t0, 1500));
    assert_eq!(session_reads(&env), reads, "back to once a second");
    // A later file without the flag: on again at the next read.
    r.swap_reasons(Reasons::default(), "refresh: Updated");
    r.tick(&mut env, ms(t0, 2000));
    assert_eq!(r.overlay().bench.len(), 2);
    let log = read_log(&dir, "augur.log");
    assert!(log.contains("Card reasons: v0; refresh: Updated; bench labels turned off\n"), "{log}");
    assert!(log.contains("Card reasons: v0; refresh: Updated\n"), "{log}");
    assert_eq!(log.matches("bench labels turned off").count(), 1, "{log}");
    assert_eq!(log.matches("Bench labels: hidden (turned off in the data)").count(), 1, "{log}");
    let _ = std::fs::remove_dir_all(&dir);
}
