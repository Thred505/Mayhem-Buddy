//! The game loop over ordinary hiccups and long runs: lost sessions, a closed client, a window
//! mode switched mid-game, cards that can't be read or seen, a deleted logs folder, and fifty games
//! in a row. Each test ticks the loop at the times it asks for, as `run` does.

use super::tests::{CLIENT_576, FakeEnv, bench_pack, logs_dir, ms, pack, read_log, this_game};
use super::*;
use crate::watch::tests::{bands_differ, capture_of, line, retitled, screen_sized, screen_with_cards};
use augur_core::geometry::card_frames;
use augur_core::matcher::Line;
use augur_core::pack::{Augment, Rarity};
use augur_core::reader::Warm;
use augur_core::settings::CardLook;
use augur_core::triggers::Trigger;
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

/// OCR whose answer the test can change. It answers the same whatever the image, so it takes
/// small ones: the band it is given is quick to make in a debug build.
struct Lines(RefCell<Vec<Line>>);

impl Ocr for Lines {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
        Some(self.0.borrow().clone())
    }
    fn max_side(&self) -> u32 {
        64
    }
    /// Counted on this test's thread, which runs the loop.
    fn ready(&self) -> Ready {
        READIES.with(|n| n.set(n.get() + 1));
        Ready::Made { made: Duration::ZERO, warm: Warm::Done(Duration::ZERO) }
    }
    fn release(&self) -> bool {
        RELEASES.with(|n| n.set(n.get() + 1));
        true
    }
}

thread_local! {
    /// `Lines::ready`'s and `Lines::release`'s calls on this thread.
    static READIES: Cell<usize> = const { Cell::new(0) };
    static RELEASES: Cell<usize> = const { Cell::new(0) };
}

fn three_names() -> Vec<Line> {
    vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]
}

/// `FakeEnv`, counting mouse hook starts and stops and capture calls, and keeping each overlay the
/// loop would publish.
#[derive(Default)]
struct Counted {
    env: FakeEnv,
    hooked: bool,
    starts: usize,
    stops: usize,
    captures: usize,
    shown: Option<Overlay>,
    published: Vec<Overlay>,
    /// The main window's view as last published, and how many times it was.
    view: Option<View>,
    views: usize,
    /// Client-window reads, and the lobby as last published (as `run` starts: none) and each one
    /// published.
    client_reads: usize,
    lobby_shown: Option<Option<Lobby>>,
    lobbies: Vec<Option<Lobby>>,
    /// The GL driver, when the test turns it on (`see_gl_windows`).
    gl: Option<Gl>,
}

/// The GL driver as the soaks have it: each `counts` call is a pass, each champion select's end a
/// window made, and its arena grows 16 KB a pass from 31 MB of its 1024 MB.
#[derive(Default)]
struct Gl {
    counts: crate::counts::Counts,
    champ_select: bool,
}

const GL_ARENA: usize = 0x6000_0000;

/// The windows' reading as `app_loop` takes it, holding the arena the model grows, and the model on.
fn see_gl_windows(r: &mut Runner, e: &mut Counted) {
    let arena =
        crate::walk::Allocation { base: GL_ARENA, committed: 31 << 20, reserved: 1024 << 20, heap: None };
    r.see_memory(&mut Memory { found: vec![arena], ..Memory::default() }, ReadAt::Windows);
    e.gl = Some(Gl::default());
}

/// The GL lines are there, each ending in its reads' slowest time. The time isn't bounded here: the
/// fake's read takes nanoseconds, so it would time the scheduler. The real read's time is the PC
/// log's (logcheck), and the follower's own cost is `gl_mem`'s bench.
fn gl_lines_say_their_reads(dir: &Path) {
    let augur = read_log(dir, "augur.log");
    let lines = augur.lines().filter(|l| l.contains("GL driver memory, "));
    let (mut all, mut timed) = (0, 0);
    for l in lines {
        all += 1;
        let ms = l.split("the slowest ").nth(1).and_then(|t| t.strip_suffix(" ms")?.parse::<f64>().ok());
        timed += usize::from(ms.is_some());
    }
    assert!(all > 0 && timed == all, "{timed} of {all} GL lines say their slowest read");
}

/// `Counted` whose system says what it holds, so each game's start and end say their memory lines.
fn with_memory() -> Counted {
    let mut e = Counted::default();
    let mb = 1 << 20;
    e.env.resources = Some(Resources {
        gdi: 37,
        gdi_most: 40,
        user: 31,
        user_most: 32,
        private: 104 * mb,
        private_most: 152 * mb,
    });
    e.env.memory = Some(crate::resources::Memory {
        private: 111 * mb,
        largest: vec![20 * mb, 8 * mb, 4 * mb, 2 * mb, 2 * mb],
        big: 3,
        found: vec![
            crate::walk::Allocation { base: 0x1000_0000, committed: 20 * mb, reserved: 32 * mb, heap: None },
            crate::walk::Allocation {
                base: 0x2000_0000,
                committed: 8 * mb,
                reserved: 16 * mb,
                heap: Some(crate::walk::HeapIs::Process),
            },
            crate::walk::Allocation { base: 0x3000_0000, committed: 4 * mb, reserved: 4 * mb, heap: None },
            crate::walk::Allocation { base: 0x4000_0000, committed: 2 * mb, reserved: 2 * mb, heap: None },
            crate::walk::Allocation {
                base: 0x5000_0000,
                committed: 2 * mb,
                reserved: 4 * mb,
                heap: Some(crate::walk::HeapIs::Other(2)),
            },
        ],
        shown: vec![],
        counts: Some(crate::counts::Counts { windows: 3, resizes: 120, passes: 4000, connections: 300 }),
        heap: Some((61 * mb, 70 * mb)),
        heaps: 3,
        handles: 412,
        atlas: Some((16384, 64)),
        overlay: None,
        ram: None,
        working: None,
        read: std::time::Duration::from_millis(3),
    });
    e.env.trim = Some(std::time::Duration::from_millis(1));
    e.env.holders = Some(crate::holders::Holders {
        into: vec![("nvoglv64.dll".into(), 6), ("opengl32.dll".into(), 1)],
        heaps: vec![
            (crate::walk::HeapIs::Process, vec![("ntdll.dll".into(), 3)]),
            (crate::walk::HeapIs::Other(2), vec![("nvoglv64.dll".into(), 1)]),
        ],
        read: 21 << 20,
        total: 21 << 20,
        took: std::time::Duration::from_millis(14),
        ..crate::holders::Holders::default()
    });
    e
}

/// `Counted` as `run` starts: the overlay window has nothing to show yet.
fn like_app() -> Counted {
    Counted { shown: Some(Overlay::default()), lobby_shown: Some(None), ..Counted::default() }
}

impl Env for Counted {
    fn lockfile(&mut self) -> Option<Lockfile> {
        self.env.lockfile()
    }
    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
        self.env.lcu(lock, path)
    }
    fn lcu_patch(&mut self, lock: &Lockfile, path: &str, json: &str) -> Result<Response, String> {
        self.env.lcu_patch(lock, path, json)
    }
    fn live(&mut self, path: &str) -> Result<Response, String> {
        self.env.live(path)
    }
    fn game_window(&mut self) -> Option<Window> {
        self.env.game_window()
    }
    fn client_window(&mut self) -> Option<ClientWindow> {
        self.client_reads += 1;
        self.env.client_window()
    }
    fn capture(&mut self, r: Rect, into: &mut Vec<u8>) -> bool {
        self.captures += 1;
        self.env.capture(r, into)
    }
    fn release_capture(&mut self) {
        self.env.release_capture()
    }
    fn listen_clicks(&mut self, on: bool) -> bool {
        if on && !self.hooked {
            self.starts += 1;
        } else if !on && self.hooked {
            self.stops += 1;
        }
        self.hooked = on;
        self.env.listen_clicks(on)
    }
    /// Clicks made while the hook is off are never seen.
    fn clicks(&mut self) -> Vec<(i32, i32)> {
        let clicks = self.env.clicks();
        if self.hooked { clicks } else { vec![] }
    }
    fn resources(&mut self) -> Option<Resources> {
        self.env.resources()
    }
    fn memory(&mut self) -> Option<Memory> {
        self.env.memory()
    }
    fn trim_heaps(&mut self) -> Result<Duration, String> {
        self.env.trim_heaps()
    }
    fn holders(&mut self, span: Option<crate::holders::Span>) -> Option<crate::holders::Holders> {
        self.env.holders(span)
    }
    fn counts(&mut self) -> Option<crate::counts::Counts> {
        let Some(gl) = self.gl.as_mut() else { return self.env.counts() };
        let champ_select =
            self.env.lcu.get(SESSION).is_some_and(|(_, body)| body.contains("\"ChampSelect\""));
        gl.counts.passes += 1;
        if std::mem::replace(&mut gl.champ_select, champ_select) && !champ_select {
            gl.counts.windows += 1;
        }
        Some(gl.counts)
    }
    fn allocation(&mut self, base: usize) -> Option<crate::walk::AllocRead> {
        let Some(gl) = &self.gl else { return self.env.allocation(base) };
        let committed = (31 << 20) + gl.counts.passes * (16 << 10);
        Some(crate::walk::AllocRead::Held { committed, reserved: 1024 << 20 })
    }
    fn overlay_shown(&mut self) -> Option<bool> {
        self.env.overlay_shown()
    }
}

const FRONT: Window = Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: true };
/// A 480x270 game: a look costs a tenth of a 1080p one in a debug build, so fifty games stay quick.
const SMALL: Window = Window { rect: Rect { x: 0, y: 0, w: 480, h: 270 }, foreground: true };
/// Clicks on SMALL: the left, middle and right cards, and the corner.
const LEFT_CARD: (i32, i32) = (148, 112);
const MIDDLE_CARD: (i32, i32) = (240, 112);
const RIGHT_CARD: (i32, i32) = (332, 112);
/// Under the right card on SMALL: its reroll button.
const RIGHT_REROLL: (i32, i32) = (332, 185);
const CORNER: (i32, i32) = (25, 25);

fn lockfile(port: u16) -> Lockfile {
    Lockfile { port, password: "pw".into() }
}

/// In Mayhem game `id` at level 3, in Borderless, with League in front.
fn in_game(env: &mut FakeEnv, id: i64) {
    env.lock = Some(lockfile(50_000));
    env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    env.session("InProgress", 2400, id);
    env.level(3);
    env.window = Some(FRONT);
}

/// The match history of game `id`, where you picked `picks`.
fn history(env: &mut FakeEnv, id: i64, picks: &[i64]) {
    let stats: Vec<String> =
        picks.iter().enumerate().map(|(i, p)| format!(r#""playerAugment{}":{p}"#, i + 1)).collect();
    let body = format!(
        r#"{{"participantIdentities":[{{"participantId":3,"player":{{"puuid":"p-me"}}}}],
            "participants":[{{"participantId":3,"stats":{{{}}}}}]}}"#,
        stats.join(",")
    );
    env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
    env.lcu.insert(format!("/lol-match-history/v1/games/{id}"), (200, body));
}

/// The capture of a 1080p screen with or without the cards, made once.
fn cards() -> Vec<u8> {
    static CARDS: OnceLock<Vec<u8>> = OnceLock::new();
    CARDS.get_or_init(|| capture_of(&screen_with_cards(true)).0).clone()
}

fn no_cards() -> Vec<u8> {
    static NO_CARDS: OnceLock<Vec<u8>> = OnceLock::new();
    NO_CARDS.get_or_init(|| capture_of(&screen_with_cards(false)).0).clone()
}

/// Tick at the times the runner asks for (at least 50 ms apart, as `run` sleeps), up to `until`
/// milliseconds after `t0`; the last stop is `until` itself.
fn run_until(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, until: u64) {
    while *at < until {
        e.env.now = Some(ms(t0, *at));
        let next = r.tick(e, ms(t0, *at));
        publish_changed(&mut e.shown, r.overlay(), &mut |o: &Overlay| e.published.push(o.clone()));
        let next = next.saturating_duration_since(t0).as_millis() as u64;
        *at = next.clamp(*at + 50, until.max(*at + 50));
    }
}

fn run_for(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, millis: u64) {
    let until = *at + millis;
    run_until(r, e, t0, at, until);
}

/// Run for at least `millis` as `run` does: a pass, the main window's view and the overlay
/// published when they changed, then the sleep `sleep_for` gives (at most the overlay's tick while
/// it shows something). Returns the passes: how often the loop woke.
fn run_like_app(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, millis: u64) -> usize {
    let until = *at + millis;
    let mut wakes = 0;
    while *at < until {
        let now = ms(t0, *at);
        e.env.now = Some(now);
        let next = r.tick(e, now);
        publish_changed(&mut e.view, r.view(), &mut |_: &View| e.views += 1);
        publish_changed(&mut e.shown, r.overlay(), &mut |o: &Overlay| e.published.push(o.clone()));
        publish_changed(&mut e.lobby_shown, r.lobby(), &mut |l: &Option<Lobby>| e.lobbies.push(l.clone()));
        let drawn = e.shown.as_ref().is_some_and(|o| !o.is_empty());
        let lobby = e.lobby_shown.as_ref().is_some_and(Option::is_some);
        *at += sleep_for(next, now, drawn || lobby).as_millis() as u64;
        wakes += 1;
    }
    wakes
}

/// One minute as `run` paces it: the loop's wakes, the captures and the overlays published.
fn a_minute(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64) -> (usize, usize, usize) {
    let (captures, published) = (e.captures, e.published.len());
    let wakes = run_like_app(r, e, t0, at, 60_000);
    (wakes, e.captures - captures, e.published.len() - published)
}

/// Ten benches, each from the one before as the client changes them: from
/// Kayle (10), Zed (238) and Annie (1) the bench grows on the right to ten, then champions are
/// replaced in their own slots (Talon, 91, comes back in another one; Kayle is taken and given
/// back). The client never reorders a bench. Ids past the three aren't in the pack.
const TRACE: [&[i64]; 10] = [
    &[10, 238, 1, 91],
    &[10, 238, 1, 91, 32, 83],
    &[10, 238, 1, 91, 32, 83, 84, 31],
    &[10, 238, 1, 91, 32, 83, 84, 31, 78, 79],
    &[10, 238, 1, 91, 32, 83, 266, 31, 78, 79],
    &[10, 238, 1, 91, 32, 83, 266, 31, 62, 79],
    &[10, 238, 1, 75, 32, 83, 266, 31, 62, 79],
    &[10, 238, 1, 75, 32, 83, 266, 31, 62, 91],
    &[5, 238, 1, 75, 32, 83, 266, 31, 62, 91],
    &[10, 238, 1, 75, 32, 83, 266, 31, 62, 91],
];

/// The champion-select session reads so far.
fn session_reads(e: &Counted) -> usize {
    e.env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count()
}

/// Two seconds into a Mayhem champion select on a 1024x576 client: you hold a champion with no
/// spells (99), and Kayle, Zed and Annie are on the bench.
fn on_the_bench(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64) {
    e.env.lock = Some(lockfile(50_000));
    e.env.client = Some(CLIENT_576);
    e.env.session("ChampSelect", 2400, 0);
    e.env.benched(99, &[10, 238, 1]);
    run_like_app(r, e, t0, at, 2_000);
}

/// A minute of it, the bench changing every 6 s as `TRACE` has it, the client behind another
/// window from change `behind_from` on: the loop's wakes, the session reads, the client-window
/// reads, the captures, the overlays published and augur.log's growth in bytes.
fn a_bench_minute(
    r: &mut Runner,
    e: &mut Counted,
    dir: &Path,
    t0: Instant,
    at: &mut u64,
    behind_from: Option<usize>,
) -> [usize; 6] {
    let (reads, clients, captures, published) =
        (session_reads(e), e.client_reads, e.captures, e.published.len());
    let bytes = read_log(dir, "augur.log").len();
    let mut wakes = 0;
    for (k, bench) in TRACE.iter().enumerate() {
        if Some(k) == behind_from {
            e.env.client = Some(ClientWindow { foreground: false, ..CLIENT_576 });
        }
        e.env.benched(99, bench);
        wakes += run_like_app(r, e, t0, at, 6_000);
    }
    [
        wakes,
        session_reads(e) - reads,
        e.client_reads - clients,
        e.captures - captures,
        e.published.len() - published,
        read_log(dir, "augur.log").len() - bytes,
    ]
}

#[test]
fn a_minute_of_champion_select_with_the_bench_labels_off_costs_what_it_did() {
    let dir = logs_dir("bench-off-minute");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    // No play styles, so no spells: nothing to dock, and with the labels off nothing to draw.
    let mut r = Runner::new(&ocr, bench_pack(), &dir, t0).with_bench_gate(false);
    let mut e = like_app();
    let mut at = 0;
    on_the_bench(&mut r, &mut e, t0, &mut at);
    let [wakes, reads, clients, captures, published, bytes] =
        a_bench_minute(&mut r, &mut e, &dir, t0, &mut at, None);
    println!(
        "bench labels off: {wakes} wakes, {reads} session reads, {clients} client reads, \
         {published} published, {bytes} B of augur.log a minute"
    );
    // Measured before the labels: 60 wakes and 60 reads, one a second (the gameflow's 2 s polls
    // fall on them); plus 20 %.
    assert!(wakes <= 72 && (59..=61).contains(&reads), "{wakes} wakes, {reads} reads");
    assert_eq!((clients, captures, published), (0, 0, 0), "nothing read or drawn for a bench");
    // Ten "Bench:" lines, 68 to 117 bytes as the bench grows to ten (1,065 B), and nothing else;
    // plus 20 %.
    assert!(bytes <= 1280, "{bytes} bytes");
    assert!(!read_log(&dir, "augur.log").contains("Bench labels:"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_minute_of_champion_select_with_the_bench_labelled_keeps_to_its_budget() {
    let dir = logs_dir("bench-on-minute");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, bench_pack(), &dir, t0).with_bench_gate(true);
    let mut e = like_app();
    let mut at = 0;
    on_the_bench(&mut r, &mut e, t0, &mut at);
    assert!(on_screen(&e).is_some_and(|o| o.bench.len() == 2), "Kayle's and Annie's labels");
    let before = read_log(&dir, "augur.log").len();
    // Eight changes in front, then behind another window for the last two.
    let [wakes, reads, clients, captures, published, bytes] =
        a_bench_minute(&mut r, &mut e, &dir, t0, &mut at, Some(8));
    println!(
        "bench labelled: {wakes} wakes, {reads} session reads, {clients} client reads, \
         {published} published, {bytes} B of augur.log a minute"
    );
    // Measured 508: ten a second while the labels show (a read on every third 100 ms wake), about
    // three and a third while they don't (a read every 300 ms). The budget is the spells window's
    // champion select: one wake per 100 ms, plus 20 %.
    assert!(wakes <= 720, "{wakes} wakes");
    assert!((199..=201).contains(&reads), "every 300 ms while labelled: {reads} reads");
    assert!(clients <= wakes && captures == 0, "{clients} client reads, {captures} captures");
    // Each change hides the labels for a read and shows them again: two publishes a change.
    assert!(published <= 2 * 10 + 2, "{published} published");
    // Ten "Bench:" lines (1,065 B, as in the gate-off row) and one label line of 72: behind another
    // window. Plus 20 %.
    assert!(bytes <= 1365, "{bytes} bytes");
    let log = read_log(&dir, "augur.log");
    let added = &log[before..];
    assert_eq!(added.matches("Bench labels: ").count(), 1, "{added}");
    assert!(added.contains("Bench labels: hidden (client behind another window)\n"), "{added}");
    assert!(!log.contains("bench changing"), "a swap in flight says nothing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_minute_of_champion_select_with_the_spells_window_up_and_the_bench_labelled_keeps_to_its_budget() {
    let dir = logs_dir("bench-spells-minute");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r =
        Runner::new(&ocr, bench_pack(), &dir, t0).with_spells(super::tests::spells_of).with_bench_gate(true);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    e.env.lock = Some(lockfile(50_000));
    e.env.client = Some(CLIENT_576);
    e.env.session("ChampSelect", 2400, 0);
    // You hold Annie, whose spells dock beside the client; Kayle and Zed are on the bench.
    e.env.benched(1, &[10, 238]);
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert!(r.lobby().is_some(), "Annie's spells are up");
    assert!(on_screen(&e).is_some_and(|o| o.bench.len() == 1), "Kayle's label; Zed has no number");
    let (reads, captures, published) = (session_reads(&e), e.captures, e.published.len());
    let lobbies = e.lobbies.len();
    let mut wakes = 0;
    // Ten changes, one every 6 s, as the client makes them: slot 1 is replaced in place, Lee Sin
    // (64) and Zed in turn. Kayle keeps slot 0, and her label blinks for a read at each change.
    for k in 0..10 {
        let bench: &[i64] = if k % 2 == 0 { &[10, 64] } else { &[10, 238] };
        e.env.benched(1, bench);
        wakes += run_like_app(&mut r, &mut e, t0, &mut at, 6_000);
    }
    let reads = session_reads(&e) - reads;
    let (captures, published) = (e.captures - captures, e.published.len() - published);
    println!(
        "bench labelled, spells up: {wakes} wakes, {reads} session reads, {published} published a minute"
    );
    // Measured 600, the spells window's own champion select (one wake per 100 ms, as in
    // `each_state_wakes_the_loop_within_its_budget`): each read lands on one of the window's own
    // wakes, so the labels add none.
    assert!(wakes <= 600, "{wakes} wakes");
    assert!((199..=201).contains(&reads), "every 300 ms while labelled: {reads} reads");
    assert_eq!(captures, 0, "nothing captured in champion select");
    // Each change hides the label for a read and shows it again: two publishes a change.
    assert!(published <= 2 * 10 + 2, "{published} published");
    assert_eq!(e.lobbies.len() - lobbies, 0, "the spells window stays as it was while the bench changes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The capture of SMALL's screen with or without the cards, made once.
fn small_cards() -> Vec<u8> {
    static CARDS: OnceLock<Vec<u8>> = OnceLock::new();
    CARDS.get_or_init(|| capture_of(&screen_sized(480, 270, true)).0).clone()
}

fn small_no_cards() -> Vec<u8> {
    static NO_CARDS: OnceLock<Vec<u8>> = OnceLock::new();
    NO_CARDS.get_or_init(|| capture_of(&screen_sized(480, 270, false)).0).clone()
}

/// What the overlay window shows now: `None` when it's hidden.
fn on_screen(e: &Counted) -> Option<&Overlay> {
    e.shown.as_ref().filter(|o| !o.is_empty())
}

/// Files in `dir` whose names start with `prefix`; none in a missing folder.
fn count(dir: &Path, prefix: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries.filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with(prefix))).count()
}

/// What augur.log says when a client API fails, or the data lacks the game's champion: games that
/// went as they should say none of it.
fn no_api_trouble(dir: &Path) {
    const TROUBLE: [&str; 5] = [
        "couldn't read an answer",
        "still no answer Augur can read",
        "a phase Augur doesn't know",
        "isn't in the data",
        "The startup update stopped",
    ];
    let log = read_log(dir, "augur.log");
    let said: Vec<&str> = log.lines().filter(|l| TROUBLE.iter().any(|t| l.contains(t))).collect();
    assert!(said.is_empty(), "{said:#?}");
}

/// The files in the logs folder, by name, with their sizes.
fn files_in(dir: &Path) -> Vec<(String, u64)> {
    let mut files: Vec<(String, u64)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap())
        .map(|e| (e.file_name().into_string().unwrap(), e.metadata().unwrap().len()))
        .collect();
    files.sort();
    files
}

/// The names in the logs folder.
fn names_in(dir: &Path) -> Vec<String> {
    files_in(dir).into_iter().map(|(name, _)| name).collect()
}

/// A name the app writes in the logs folder: augur.log, and the files `report::made_following_games`
/// names (augur.log's old copies, saved title bands, and the Live Client's field names).
fn ours(name: &str) -> bool {
    name == "augur.log" || crate::report::made_following_games(name)
}

#[test]
fn three_failed_session_reads_keep_the_game() {
    let dir = logs_dir("flap");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    e.env.clicks = vec![(960, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 2_000);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    // The client's API stops answering for three polls (6 s) while the game answers.
    let session = e.env.lcu.remove(SESSION).unwrap();
    run_until(&mut r, &mut e, t0, &mut at, 11_500);
    e.env.lcu.insert(SESSION.into(), session);
    run_until(&mut r, &mut e, t0, &mut at, 16_000);
    let augur = read_log(&dir, "augur.log");
    assert_eq!(augur.matches("Mayhem game started").count(), 1, "{augur}");
    assert!(!augur.contains("Game over"), "{augur}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    assert_eq!(r.status(), Status::InGame);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_closed_client_leaves_the_game_to_the_live_client() {
    let dir = logs_dir("client-gone");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(no_cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 3_000);
    // "Close client during game": the client process and its lockfile go; the game goes on.
    let lock = e.env.lock.take();
    let lcu = std::mem::take(&mut e.env.lcu);
    run_until(&mut r, &mut e, t0, &mut at, 20_000);
    assert_eq!(r.status(), Status::InGame);
    e.env.screen = Some(cards());
    run_until(&mut r, &mut e, t0, &mut at, 21_000);
    assert_eq!(r.status(), Status::ReadingCards);
    e.env.clicks = vec![(960, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 22_000);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 25_000);
    // The game ends: its window and the Live Client go.
    (e.env.live, e.env.window) = (None, None);
    run_until(&mut r, &mut e, t0, &mut at, 35_000);
    assert_eq!(r.status(), Status::WaitingForLeague);
    // The client comes back after the game, and the match history has it.
    (e.env.lock, e.env.lcu) = (lock, lcu);
    e.env.session("EndOfGame", 2400, 77);
    history(&mut e.env, 77, &[2]);
    run_until(&mut r, &mut e, t0, &mut at, 80_000);
    let game = this_game(&dir);
    for line in [
        "League client closed",
        "Cards: S Mystic Punch | B Sneakerhead | few games Symphony of War",
        "Picked Sneakerhead",
        "Game over. Picks recorded: Sneakerhead",
        "League client found (port 50000)",
        "Pick check, game 77: 1 of 1 picks match",
    ] {
        assert!(game.contains(line), "{line:?} in\n{game}");
    }
    let starts = read_log(&dir, "augur.log").matches("Mayhem game started").count();
    assert_eq!(starts, 1, "the game didn't start again");
    assert!(!e.hooked);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn borderless_mid_game_starts_reading() {
    let dir = logs_dir("borderless");
    // The screen never shows cards, so there are no names to read.
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    e.env.screen = Some(no_cards());
    let mut at = 0;
    let settings_reads = |e: &Counted| e.env.asked.iter().filter(|a| *a == GAME_SETTINGS).count();
    run_until(&mut r, &mut e, t0, &mut at, 10_000);
    assert_eq!(r.status(), Status::SetBorderless);
    assert_eq!((e.captures, settings_reads(&e)), (0, 1), "read once at the start; nothing captured");
    // The player follows the advice.
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    run_until(&mut r, &mut e, t0, &mut at, 12_000);
    assert_eq!(r.status(), Status::InGame);
    assert!(e.captures > 0);
    // Read every 10 s in a game: at 0, 10, 20, 30, 40 and 50 s.
    run_until(&mut r, &mut e, t0, &mut at, 60_000);
    assert_eq!(settings_reads(&e), 6);
    let game = this_game(&dir);
    assert_eq!(game.matches("League is in Borderless now").count(), 1, "{game}");
    assert!(!e.hooked && !r.game.tracker.cards_up(), "no cards came up:\n{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// OCR that never finds an augment name, counting its calls. It takes small images, so the band
/// it is given is quick to make in a debug build.
struct Blind(Cell<usize>);

impl Ocr for Blind {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
        self.0.set(self.0.get() + 1);
        Some(vec![line("Shop", 0.5)])
    }
    fn max_side(&self) -> u32 {
        64
    }
}

/// Cards up in `window` for `millis` at level 3, unread, each look showing the next of `screens`.
/// Returns the OCR calls.
fn unread_cards_for(dir: &Path, millis: u64, window: Window, screens: &[Vec<u8>]) -> usize {
    let ocr = Blind(Cell::new(0));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.window = Some(window);
    let (mut at, mut looks) = (0, 0);
    while at < millis {
        e.env.screen = Some(screens[looks % screens.len()].clone());
        let next = r.tick(&mut e, ms(t0, at));
        looks += 1;
        at = (next.saturating_duration_since(t0).as_millis() as u64).max(at + 50);
    }
    ocr.0.get()
}

#[test]
fn changing_unread_band_backs_off() {
    let dir = logs_dir("unread");
    // The middle title toggles a block between black and white at each look. In the small game,
    // where looks are quick: the reader's pace is the same at any size.
    let (base, w, h) = capture_of(&screen_sized(480, 270, true));
    let screens = [0, 255].map(|v| retitled(&base, w, h, v));
    assert!(bands_differ(&screens[0], &screens[1], w, h));
    // Two looks: the second look's other band is read too (two OCR passes a read).
    let first_second = unread_cards_for(&dir, 1_000, SMALL, &screens);
    assert_eq!(first_second, 4, "one unread look doesn't hold back the next band");
    let ocr_calls = unread_cards_for(&dir, 60_000, SMALL, &screens);
    let unread = read_log(&dir, "augur.log").matches("Cards up but unread").count();
    assert!(ocr_calls <= 64, "{ocr_calls} OCR calls in a minute");
    assert!(unread <= 5, "{unread} lines");
    assert!(count(&dir, "band-") <= 5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The 1080p cards with a block of the title band dark: a look the OCR can't read (the cards fading
/// in, or a hover).
fn cards_unreadable() -> Vec<u8> {
    let cap = capture_rect(FRONT.rect);
    let (w, h) = cap.pixel_size().expect("the 1080p window has a capture area");
    let unreadable = retitled(&cards(), w, h, 255);
    assert!(bands_differ(&cards(), &unreadable, w, h));
    unreadable
}

#[test]
fn an_unreadable_first_look_is_read_again_at_the_next_look() {
    let dir = logs_dir("fade-in");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards_unreadable());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1);
    assert!(r.game.reader.reads() == 1 && !r.game.tracker.cards_up(), "the first look was read, and failed");
    assert!(!this_game(&dir).contains("Cards up but unread"), "one unread look is no evidence");
    // The cards have faded in.
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(cards());
    run_until(&mut r, &mut e, t0, &mut at, 600);
    assert!(r.game.tracker.cards_up() && e.hooked, "read at the next look, 0.5 s later");
    e.env.clicks = vec![(960, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 3_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_unreadable_look_keeps_the_cards_up() {
    let dir = logs_dir("hover");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(r.game.tracker.cards_up() && e.hooked);
    // One look the OCR can't read.
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(cards_unreadable());
    let read = r.game.reader.reads();
    run_until(&mut r, &mut e, t0, &mut at, 1_200);
    assert!(
        r.game.reader.reads() == read + 1 && r.game.last_slots.is_none(),
        "the hover look was read, and failed"
    );
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(cards());
    run_until(&mut r, &mut e, t0, &mut at, 4_000);
    let game = this_game(&dir);
    assert!(r.game.tracker.cards_up() && e.hooked && e.stops == 0, "{game}");
    assert!(r.game.tracker.picks().is_empty() && !game.contains("Cards closed"), "{game}");
    assert!(!game.contains("Cards up but unread"), "one unread look is no evidence:\n{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_popup_over_the_cards_then_a_pick_as_they_come_back_is_a_known_pick() {
    // Item 13's second (2026-12-08): the cards gone 2 s with no click, then clicked the moment they
    // come back, before a look has seen them.
    let dir = logs_dir("popup");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(r.game.tracker.cards_up() && e.hooked);
    e.env.screen = Some(no_cards());
    ocr.0.borrow_mut().clear();
    run_until(&mut r, &mut e, t0, &mut at, 3_000);
    assert!(r.game.tracker.hidden() && e.hooked && e.stops == 0, "the hook stays on while hidden");
    e.env.screen = Some(cards());
    *ocr.0.borrow_mut() = three_names();
    e.env.clicks = vec![(960, 450)];
    // The next look (the cards pace, in the watch) still finds them: the pick's animation. A click
    // in the watch brings no look sooner: the click check's tests are in run/tests/reader.rs.
    run_until(&mut r, &mut e, t0, &mut at, 3_300);
    assert!(this_game(&dir).contains("Clicked card 2"));
    e.env.screen = Some(no_cards());
    ocr.0.borrow_mut().clear();
    run_until(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_long_hover_then_a_click_on_the_hovered_card_is_a_known_pick() {
    // A tooltip over the titles for 2.6 s. The pixel check still sees the cards;
    // the first unread look is read, the next ones repeat it (`Same`). Then a click on card 3.
    let dir = logs_dir("long-hover");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(cards_unreadable());
    run_until(&mut r, &mut e, t0, &mut at, 3_600);
    assert!(r.game.tracker.cards_up() && e.hooked && e.stops == 0, "the cards stay up through the hover");
    e.env.clicks = vec![(1328, 450)];
    run_until(&mut r, &mut e, t0, &mut at, 3_800);
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 6_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(3)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_saves_five_unread_bands_then_says_so_once_a_minute() {
    let dir = logs_dir("unread-cap");
    // Three bands, each up for 4 s (8 looks): read twice in a row at the 2 s retry, so each is
    // evidence once, then the next band.
    let (base, w, h) = capture_of(&screen_sized(480, 270, true));
    let bands = [0, 128, 255].map(|v| retitled(&base, w, h, v));
    for k in 0..3 {
        assert!(bands_differ(&bands[k], &bands[(k + 1) % 3], w, h));
    }
    let screens: Vec<Vec<u8>> = bands.iter().flat_map(|b| std::iter::repeat_n(b.clone(), 8)).collect();
    unread_cards_for(&dir, 120_000, SMALL, &screens);
    let augur = read_log(&dir, "augur.log");
    let lines: Vec<&str> = augur.lines().filter(|l| l.contains("Cards up but unread")).collect();
    assert_eq!(count(&dir, "band-"), 5);
    assert_eq!(lines.len(), 6, "five saved, then one a minute:\n{augur}");
    assert_eq!(lines.iter().filter(|l| l.contains(". Saved ")).count(), 5);
    assert!(lines[5].contains("Not saved"), "{}", lines[5]);
    // Each saved image is named by its file alone, which is in the logs folder.
    for l in lines.iter().filter(|l| l.contains(". Saved ")) {
        let name = &l[l.find(". Saved ").unwrap() + ". Saved ".len()..];
        assert!(name.starts_with("band-") && name.ends_with(".png") && !name.contains(['/', '\\']), "{l}");
        assert!(dir.join(name).exists(), "{l}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What changes at a time in `partly_read_until`: OCR's answer (with another title band), a click,
/// the screen without cards (until the next answer), or the game's level.
enum Step<'s> {
    Answer(&'s [Line]),
    Click((i32, i32)),
    Close,
    Level(i64),
}

/// Cards up in the small game until `millis`, OCR answering `answers` (each from its time in ms, the
/// first at 0). Each answer comes with another title band, so the next look reads it. `events` come
/// at their times: a click, or (`None`) the screen without cards until the next answer. Returns the
/// runner for the test to read.
fn partly_read_until<'a>(
    ocr: &'a Lines,
    dir: &Path,
    millis: u64,
    answers: &[(u64, Vec<Line>)],
    events: &[(u64, Option<(i32, i32)>)],
) -> Runner<'a> {
    partly_read(ocr, dir, millis, answers, events, |_, _| {})
}

/// `partly_read_until`, with `setup` run on the runner and its world before the game starts.
fn partly_read<'a>(
    ocr: &'a Lines,
    dir: &Path,
    millis: u64,
    answers: &[(u64, Vec<Line>)],
    events: &[(u64, Option<(i32, i32)>)],
    setup: impl FnOnce(&mut Runner<'a>, &mut Counted),
) -> Runner<'a> {
    let mut steps: Vec<(u64, Step)> = answers.iter().map(|(t, names)| (*t, Step::Answer(names))).collect();
    steps.extend(events.iter().map(|(t, click)| (*t, click.map_or(Step::Close, Step::Click))));
    partly_read_steps(ocr, dir, millis, steps, setup)
}

/// `partly_read`, with `steps` at their times in ms (an answer at 0 first; at the same time, in their
/// order).
fn partly_read_steps<'a>(
    ocr: &'a Lines,
    dir: &Path,
    millis: u64,
    mut steps: Vec<(u64, Step)>,
    setup: impl FnOnce(&mut Runner<'a>, &mut Counted),
) -> Runner<'a> {
    let t0 = Instant::now();
    let mut r = Runner::new(ocr, pack(), dir, t0);
    let mut e = Counted::default();
    setup(&mut r, &mut e);
    in_game(&mut e.env, 77);
    e.env.window = Some(SMALL);
    let (base, w, h) = capture_of(&screen_sized(480, 270, true));
    steps.sort_by_key(|s| s.0);
    let mut at = 0;
    for (k, (from, step)) in steps.into_iter().enumerate() {
        run_until(&mut r, &mut e, t0, &mut at, from);
        match step {
            Step::Answer(names) => {
                *ocr.0.borrow_mut() = names.to_vec();
                e.env.screen = Some(retitled(&base, w, h, (k * 50) as u8));
            }
            Step::Click(click) => e.env.clicks = vec![click],
            Step::Close => e.env.screen = Some(small_no_cards()),
            Step::Level(level) => e.env.level(level),
        }
    }
    run_until(&mut r, &mut e, t0, &mut at, millis);
    r
}

/// The lines in augur.log in `dir` that say a card stayed unread.
fn still_unread(dir: &Path) -> Vec<String> {
    read_log(dir, "augur.log")
        .lines()
        .filter(|l| l.contains("still unread after"))
        .map(String::from)
        .collect()
}

fn two_names() -> Vec<Line> {
    vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]
}

#[test]
fn a_card_still_unread_three_seconds_after_its_cards_read_says_once_what_was_read_there() {
    // Two of three cards read; OCR reads the third title as no augment. 3 s on (after the watch's
    // one re-read had its chance), augur.log says what was read in its column, once.
    let ocr = Lines(RefCell::new(vec![]));
    let mut answer = two_names();
    answer.push(line("Tak'em Dwn", 0.74));
    let early = logs_dir("partly-read-early");
    partly_read_until(&ocr, &early, 2_900, &[(0, answer.clone())], &[]);
    assert!(still_unread(&early).is_empty(), "{:?}", still_unread(&early));
    let dir = logs_dir("partly-read");
    partly_read_until(&ocr, &dir, 20_000, &[(0, answer)], &[]);
    // The band's line, at the band's middle, as a fraction of the capture.
    let (_, _, h) = capture_of(&screen_sized(480, 270, true));
    let (top, rows) = augur_core::geometry::band_rows(h);
    let y = (top as f32 + 0.5 * rows as f32) / h as f32;
    let lines = still_unread(&dir);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(&format!("Card 3 still unread after 3 s; read there: \"Tak'em Dwn\" (y {y:.3})")),
        "{}",
        lines[0]
    );
    assert_eq!(count(&dir, "band-"), 0, "a line, no image");
    let _ = std::fs::remove_dir_all(&early);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rerolls_of_the_other_cards_say_an_unread_card_once() {
    // The two read cards are rerolled three times; the unread card stays as it is.
    let ocr = Lines(RefCell::new(vec![]));
    let dir = logs_dir("partly-read-rerolls");
    let rerolled = |a: &str, b: &str| vec![line(a, 0.26), line(b, 0.5)];
    let answers = [
        (0, two_names()),
        (4_000, rerolled("Symphony of War", "Sneakerhead")),
        (8_000, rerolled("Symphony of War", "Mystic Punch")),
        (12_000, rerolled("Sneakerhead", "Mystic Punch")),
    ];
    partly_read_until(&ocr, &dir, 20_000, &answers, &[]);
    assert_eq!(still_unread(&dir).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_title_that_fades_in_within_a_second_says_nothing() {
    let ocr = Lines(RefCell::new(vec![]));
    let dir = logs_dir("partly-read-fade-in");
    let three = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)];
    partly_read_until(&ocr, &dir, 20_000, &[(0, two_names()), (1_000, three)], &[]);
    assert!(still_unread(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn after_a_pick_the_next_screens_unread_card_is_said_too() {
    // Each pick's screen is new cards: a card unread on the next one is said as well.
    let ocr = Lines(RefCell::new(vec![]));
    let dir = logs_dir("partly-read-two-picks");
    let (first, next) = (two_names(), vec![line("Symphony of War", 0.26), line("Sneakerhead", 0.5)]);
    // The next screen comes at level 7: a pick level, when the reader looks for it.
    let steps = vec![
        (0, Step::Answer(&first)),
        (5_000, Step::Click(LEFT_CARD)),
        (6_000, Step::Close),
        (12_000, Step::Level(7)),
        (12_000, Step::Answer(&next)),
    ];
    let r = partly_read_steps(&ocr, &dir, 24_000, steps, |_, _| {});
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)], "{}", read_log(&dir, "augur.log"));
    assert_eq!(still_unread(&dir).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_the_mouse_hook_a_card_gone_unread_shows_no_mark() {
    // Three cards read, then card 3 unread: with no clicks to tell a reroll from a hover, its mark goes.
    let ocr = Lines(RefCell::new(vec![]));
    let three = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)];
    let answers = [(0, three), (3_000, two_names())];
    for (hook, marks) in [(false, 2), (true, 3)] {
        let dir = logs_dir(&format!("unread-hook-{hook}"));
        let r = partly_read(&ocr, &dir, 5_000, &answers, &[], |r, e| {
            r.swap_styles(super::tests::styles(), "built in", &[]);
            e.env.refuse_hook = !hook;
        });
        assert_eq!(r.overlay().cards.len(), marks, "hook {hook}: {}", read_log(&dir, "augur.log"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The play styles in place, so the overlay has its marks.
fn styled(r: &mut Runner, _: &mut Counted) {
    r.swap_styles(super::tests::styles(), "built in", &[]);
}

#[test]
fn a_card_slot_that_reads_starts_over() {
    // Card 3 unread (said), then read, then its reroll clicked and unread again (a new card, the two others
    // stay): its mark goes, a pick of it is unknown, and it's said again 3 s after it went unread, not at once.
    let ocr = Lines(RefCell::new(vec![]));
    let three = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)];
    let answers = [(0, two_names()), (5_000, three), (9_000, two_names())];
    let reroll = [(8_500, Some(RIGHT_REROLL))];
    let marks = logs_dir("partly-read-again-marks");
    let r = partly_read(&ocr, &marks, 10_000, &answers, &reroll, styled);
    let frames: Vec<Rect> = r.overlay().cards.iter().map(|c| c.frame).collect();
    let client = Rect { x: 0, y: 0, ..SMALL.rect };
    assert_eq!(frames, card_frames(client, Layout::Three)[..2], "{}", read_log(&marks, "augur.log"));
    let early = logs_dir("partly-read-again-early");
    partly_read(&ocr, &early, 11_900, &answers, &reroll, styled);
    assert_eq!(still_unread(&early).len(), 1);
    // After its second line, card 3 clicked and the cards gone: an unknown pick, never the card it replaced.
    let dir = logs_dir("partly-read-again");
    let events = [(8_500, Some(RIGHT_REROLL)), (12_500, Some(RIGHT_CARD)), (13_000, None)];
    let r = partly_read(&ocr, &dir, 20_000, &answers, &events, styled);
    let log = read_log(&dir, "augur.log");
    assert_eq!(still_unread(&dir).len(), 2, "{log}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Unknown], "{log}");
    assert!(log.contains("Reroll, card 3: Symphony of War -> (unread). Cards: "), "{log}");
    let _ = std::fs::remove_dir_all(&marks);
    let _ = std::fs::remove_dir_all(&early);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_game_says_an_unread_card_again() {
    // No pick in between: the next game's start clears what the last one said.
    let ocr = Lines(RefCell::new(two_names()));
    let dir = logs_dir("partly-read-next-game");
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 10_000);
    assert_eq!(still_unread(&dir).len(), 1);
    e.env.screen = Some(small_no_cards());
    e.env.session("EndOfGame", 2400, 77);
    run_for(&mut r, &mut e, t0, &mut at, 2_100);
    e.env.session("Lobby", 2400, 0);
    run_for(&mut r, &mut e, t0, &mut at, 4_000);
    in_game(&mut e.env, 78);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_cards());
    run_for(&mut r, &mut e, t0, &mut at, 10_000);
    assert_eq!(still_unread(&dir).len(), 2, "{}", read_log(&dir, "augur.log"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unread_card_lines_stop_at_five_a_game() {
    // Three screens with three of four cards unread past 3 s each: lines for the first five only.
    let ocr = Lines(RefCell::new(vec![]));
    let dir = logs_dir("partly-read-cap");
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let slots = [Some(1), None, None, None];
    for round in 0..3 {
        let at = t0 + Duration::from_secs(10 * round);
        r.unread_slots(&slots, Layout::Four, 1536, 712, at);
        r.unread_slots(&slots, Layout::Four, 1536, 712, at + UNREAD_SLOT_AFTER);
        // A pick: the next screen's cards are new.
        (r.game.slot_unread, r.game.slot_said) = ([None; 4], [false; 4]);
    }
    assert_eq!(still_unread(&dir).len(), UNREAD_SLOT_LINES as usize);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failing_captures_keep_the_hook_and_slow_the_reader() {
    let dir = logs_dir("no-look-capture");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(e.hooked && r.game.tracker.cards_up());
    // League stays in front; every capture fails for ten minutes.
    e.env.screen = None;
    let before = e.captures;
    run_for(&mut r, &mut e, t0, &mut at, 600_000);
    let captures = e.captures - before;
    assert!(captures < 500, "{captures} captures in 10 minutes");
    assert!(e.hooked && e.starts == 1, "the hook stays on");
    // A click still counts against the cards' click areas; then the cards close.
    e.env.clicks = vec![(960, 450)];
    run_for(&mut r, &mut e, t0, &mut at, 2_000);
    e.env.screen = Some(no_cards());
    run_for(&mut r, &mut e, t0, &mut at, 2_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn league_back_in_front_gets_the_hook_back_at_once() {
    let dir = logs_dir("back-in-front");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    // Behind for 6.6 s: past the 5 s of the capture-failure backoff, between two of its looks.
    e.env.window = Some(Window { foreground: false, ..FRONT });
    run_until(&mut r, &mut e, t0, &mut at, 7_600);
    assert!(!e.hooked);
    e.env.window = Some(FRONT);
    run_for(&mut r, &mut e, t0, &mut at, 200);
    assert!(e.hooked, "the hook is back within 200 ms");
    e.env.clicks = vec![(960, 450)];
    run_for(&mut r, &mut e, t0, &mut at, 400);
    e.env.screen = Some(no_cards());
    run_for(&mut r, &mut e, t0, &mut at, 2_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn league_behind_drops_the_hook() {
    let dir = logs_dir("no-look-behind");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(e.hooked && r.game.tracker.cards_up());
    e.env.window = Some(Window { foreground: false, ..FRONT });
    let before = e.captures;
    run_for(&mut r, &mut e, t0, &mut at, 5_000);
    assert!(!e.hooked, "the hook is off within 5 s");
    run_for(&mut r, &mut e, t0, &mut at, 595_000);
    assert_eq!(e.captures, before, "nothing captured while League is behind");
    assert!(!e.hooked);
    e.env.window = Some(FRONT);
    run_for(&mut r, &mut e, t0, &mut at, 400);
    assert!(e.hooked && e.starts == 2, "back on");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fullscreen_with_the_cards_up_stops_the_hook_and_drops_its_clicks() {
    let dir = logs_dir("fullscreen-cards-up");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    e.env.screen = Some(cards());
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(e.hooked && r.game.tracker.cards_up());
    // The player switches to Fullscreen with the cards up; the window mode is read again 10 s after
    // the start.
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    run_until(&mut r, &mut e, t0, &mut at, 10_100);
    assert_eq!(r.status(), Status::SetBorderless);
    // A click in the middle of the screen, playing in Fullscreen.
    e.env.clicks = vec![(960, 450)];
    let captures = e.captures;
    run_until(&mut r, &mut e, t0, &mut at, 15_000);
    assert!(!e.hooked && e.stops == 1, "the hook is off in Fullscreen");
    assert!(e.env.clicks.is_empty(), "the Fullscreen click was dropped");
    assert_eq!(e.captures, captures, "nothing captured in Fullscreen");
    // Back to Borderless, read at 20 s, with the same cards up; then they close.
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    run_until(&mut r, &mut e, t0, &mut at, 21_000);
    assert!(e.hooked && e.starts == 2, "the hook is back with the cards");
    e.env.screen = Some(no_cards());
    run_until(&mut r, &mut e, t0, &mut at, 23_000);
    let game = this_game(&dir);
    assert!(!game.contains("Clicked card") && !game.contains("Picked"), "{game}");
    assert!(game.contains("Cards hidden with no card clicked (0 clicks elsewhere): not a pick"), "{game}");
    assert_eq!(r.game.tracker.picks(), &[]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deleted_logs_folder_is_made_again_at_a_game_s_start() {
    let dir = logs_dir("deleted");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    // A line sets augur.log's last look, in real time: the game starts well inside the next one.
    r.say("before the clean-up");
    std::fs::remove_dir_all(&dir).unwrap();
    let mut e = Counted::default();
    in_game(&mut e.env, 77);
    let mut at = 0;
    run_until(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(read_log(&dir, "augur.log").contains(" Mayhem game started\n"));
    assert_eq!(count(&dir, "game-"), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pack()` and two more augments, Goliath (5) and Firebrand (6), so a game's second screen can share
/// no card with its first.
fn soak_pack() -> DataPack {
    let mut pack = pack();
    for (id, name) in [(5, "Goliath"), (6, "Firebrand")] {
        pack.augments.push(Augment { id, name: name.into(), rarity: Rarity::Gold, tags: vec![] });
    }
    pack
}

#[test]
fn fifty_games_with_restarts_stay_bounded() {
    let dir = logs_dir("soak");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, soak_pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = with_memory();
    see_gl_windows(&mut r, &mut e);
    let (cards, w, h) = capture_of(&screen_sized(480, 270, true));
    let empty = capture_of(&screen_sized(480, 270, false)).0;
    // A reroll changes the middle title.
    let rerolled = retitled(&cards, w, h, 255);
    assert!(bands_differ(&cards, &rerolled, w, h));
    let mut at = 0;
    let mut sizes = vec![];
    for g in 0..50u64 {
        if g % 10 == 0 {
            // The client closes and comes back on a new port.
            e.env.lock = None;
            e.env.lcu.clear();
            run_for(&mut r, &mut e, t0, &mut at, 12_000);
            assert_eq!(r.status(), Status::WaitingForLeague);
        }
        e.env.lock = Some(lockfile(50_000 + g as u16));
        e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        let id = 1000 + g as i64;
        e.env.session("InProgress", 2400, id);
        e.env.build(3, false);
        e.env.window = Some(SMALL);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        // Screen 1: read, click the middle card, close.
        *ocr.0.borrow_mut() = three_names();
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![MIDDLE_CARD];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        // Screen 2 at level 7, all new cards: a reroll, then a click on the left card.
        e.env.build(7, false);
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Goliath", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        *ocr.0.borrow_mut() =
            vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(rerolled.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![LEFT_CARD, CORNER];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        // Screen 3 at level 11: cards up but unread (a band is saved), while dead.
        e.env.build(11, true);
        *ocr.0.borrow_mut() = vec![line("Shop", 0.5)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 5_000);
        assert!(count(&dir, "band-") >= 1, "game {g}: an unread band was saved");
        e.env.screen = Some(empty.clone());
        e.env.build(11, false);
        run_for(&mut r, &mut e, t0, &mut at, 20_000);
        // The game ends; the history has it on a later try.
        e.env.session("EndOfGame", 2400, id);
        run_for(&mut r, &mut e, t0, &mut at, 2_100);
        assert!(!e.hooked, "game {g}: the hook is off once the game ends");
        assert_eq!(count(&dir, "band-"), 0, "game {g}: bands cleared at the end");
        assert!(r.game.tracker.picks().is_empty() && !r.game.tracker.cards_up(), "game {g}");
        run_for(&mut r, &mut e, t0, &mut at, 5_000);
        history(&mut e.env, id, &[2, 4]);
        run_for(&mut r, &mut e, t0, &mut at, 15_000);
        assert!(r.history.is_none(), "game {g}: the check finished");
        let game = this_game(&dir);
        assert!(game.contains(&format!("Pick check, game {id}: 2 of 2 picks match")), "game {g}:\n{game}");
        assert_eq!(game.matches("Live Client fields:").count(), 1, "game {g}:\n{game}");
        assert_eq!(names_in(&dir), ["augur.log"], "game {g}: no game log, no band, no field file");
        e.env.session("Lobby", 2400, 0);
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        sizes.push(std::fs::metadata(dir.join("augur.log")).unwrap().len());
        e.env.asked.clear();
    }
    let last = this_game(&dir);
    for line in ["Reroll, card 2: Goliath -> Mystic Punch", "Clicked card 1", "Pick check, game 1049"] {
        assert!(last.contains(line), "{line:?} in\n{last}");
    }
    assert_eq!(count(&dir, "live-fields-"), 0);
    // The overlay: card marks and the panel while dead both came up, and never in one value.
    let published = &e.published;
    assert!(published.iter().all(|o| o.cards.is_empty() || o.combo.is_none()), "marks and panel at once");
    let marks = published.iter().filter(|o| !o.cards.is_empty()).count();
    let panels = published.iter().filter(|o| o.combo.is_some()).count();
    assert!(marks >= 100 && panels >= 50, "{marks} with marks, {panels} with the panel");
    assert_eq!(e.starts, e.stops);
    assert!(e.starts >= 100 && !e.hooked, "{} hook starts", e.starts);
    // Each game's end lets its engine go and trims once; each start made one.
    assert_eq!((RELEASES.with(Cell::get), e.env.trims), (50, 50));
    assert_eq!(READIES.with(Cell::get), 50);
    // augur.log's growth for games 1 to 49, each within 10 % of its kind's mean: the games that
    // start with a client restart log a few more lines.
    let growth: Vec<(u64, u64)> = sizes.windows(2).zip(1..).map(|(w, g)| (g, w[1] - w[0])).collect();
    // At most this many bytes of augur.log a game: 2304, plus 80 for `Card reader time: …`, 170
    // for `Game data: …` (165 measured, with its `, 1 refused`), 80 for where the game's two card
    // clicks landed (`at x …, y … of the game window`), and the memory lines: 630 for `Memory at
    // the game's start`, 120 for `OCR engine for this game`, 190 for `Resources at the game's end`,
    // 210 for `Trim at the game's end`, 590 for `Memory after the trim` and 590 for `Memory a second
    // after the game's end` (628, 117, 186, 174, 581 and 580 measured, each walk with its five
    // largest allocations and the counts so far), 220 for `Memory holders` (217 measured, with
    // nothing grown), 160 for `Cards hidden: …` and `Mouse hook: …`, measured on their short
    // forms (no hide, no mouse events: 40 and 58), and 360 for `GL driver memory, before game N`
    // and 360 for `GL driver memory, game N` (356 and 352 measured, the arena past 100 MB, with the
    // overlay shown and soon after drawing parts).
    let most = 2304 + 80 + 170 + 80 + 630 + 120 + 190 + 210 + 590 + 590 + 220 + 160 + 360 + 360;
    for restart in [false, true] {
        let kind: Vec<(u64, u64)> =
            growth.iter().copied().filter(|(g, _)| (g % 10 == 0) == restart).collect();
        let mean = kind.iter().map(|(_, bytes)| bytes).sum::<u64>() / kind.len() as u64;
        for (g, bytes) in kind {
            assert!(
                bytes < most && bytes.abs_diff(mean) * 10 <= mean,
                "game {g}: {bytes} bytes of augur.log, mean {mean} (restart: {restart})"
            );
        }
    }
    gl_lines_say_their_reads(&dir);
    no_api_trouble(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a look allocates, besides what the game loop does anyway: SMALL's screen, no cards, dead
/// at level 11 with its picks owed, for 20 s of the death's looks.
#[test]
fn a_look_allocates_no_frame() {
    let dir = logs_dir("look-bytes");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, soak_pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = Counted::default();
    let empty = capture_of(&screen_sized(480, 270, false)).0;
    e.env.lock = Some(lockfile(50_000));
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    e.env.session("InProgress", 2400, 1000);
    // Dead with a pick owed: a look each half second all through.
    e.env.build(11, true);
    e.env.window = Some(SMALL);
    e.env.screen = Some(empty.clone());
    let mut at = 0;
    run_for(&mut r, &mut e, t0, &mut at, 10_000);
    let (made, captures) = (crate::heap::made(), e.captures);
    run_for(&mut r, &mut e, t0, &mut at, 20_000);
    let (made, captures) = (crate::heap::made() - made, e.captures - captures);
    assert!(captures >= 30, "{captures} looks");
    // Today about 3 KB a look besides the frame; a frame a look would be the capture's size.
    let frame = empty.len();
    assert!(made / captures < frame / 16, "{} bytes a look, the frame is {frame}", made / captures);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Twelve games of `fifty_games_with_restarts_stay_bounded`'s script, without its client restarts:
/// the bytes the loop holds at each game's end don't grow.
#[test]
fn the_loop_s_heap_is_flat_over_twelve_games() {
    let dir = logs_dir("heap-games");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, soak_pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = with_memory();
    see_gl_windows(&mut r, &mut e);
    let (cards, w, h) = capture_of(&screen_sized(480, 270, true));
    let empty = capture_of(&screen_sized(480, 270, false)).0;
    let rerolled = retitled(&cards, w, h, 255);
    let mut at = 0;
    // Made up front: its own growth would count.
    let mut held = Vec::with_capacity(12);
    e.env.lock = Some(lockfile(50_000));
    for g in 0..12u64 {
        e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        let id = 1000 + g as i64;
        e.env.session("InProgress", 2400, id);
        e.env.build(3, false);
        e.env.window = Some(SMALL);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        *ocr.0.borrow_mut() = three_names();
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![MIDDLE_CARD];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        e.env.build(7, false);
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Goliath", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        *ocr.0.borrow_mut() =
            vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(rerolled.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![LEFT_CARD, CORNER];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        e.env.build(11, true);
        *ocr.0.borrow_mut() = vec![line("Shop", 0.5)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 5_000);
        e.env.screen = Some(empty.clone());
        e.env.build(11, false);
        run_for(&mut r, &mut e, t0, &mut at, 20_000);
        e.env.session("EndOfGame", 2400, id);
        run_for(&mut r, &mut e, t0, &mut at, 7_100);
        history(&mut e.env, id, &[2, 4]);
        run_for(&mut r, &mut e, t0, &mut at, 15_000);
        e.env.session("Lobby", 2400, 0);
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        assert!(r.history.is_none(), "game {g}: the check finished");
        // The fake's own records, which grow with every request: not the loop's.
        e.env.lcu.remove(&format!("/lol-match-history/v1/games/{id}"));
        (e.env.asked, e.published, e.lobbies, e.env.spans) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        held.push(crate::heap::live());
    }
    // From the 3rd game's end (`held[2]`) on: the first games make what's made once. Measured flat
    // to 100 B.
    let grew = held[11] - held[2];
    assert!(grew <= 1024, "{grew} more bytes held after game 12 than after game 3: {held:?}");
    gl_lines_say_their_reads(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn each_state_wakes_the_loop_within_its_budget() {
    let dir = logs_dir("wakes");
    // The OCR finds names only while the cards are up: a full read of a screen without them finds
    // none.
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_spells(super::tests::spells_of);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    // Champion select, measured 600 wakes a minute: one per 100 ms; plus 20 %.
    const CHAMP_SELECT_WAKES: usize = 720;
    let (wakes, ..) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 13, "no client: {wakes} wakes");
    e.env.lock = Some(lockfile(50_000));
    e.env.session("Lobby", 2400, 0);
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.status(), Status::InLobby);
    let (wakes, ..) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 31, "lobby: {wakes} wakes");
    // Champion select, with the spells window up: the loop keeps the window's 100 ms tick, and
    // nothing else; back in the lobby, the lobby's pace again.
    e.env.client = Some(super::tests::CLIENT_WINDOW);
    e.env.session("ChampSelect", 2400, 0);
    e.env.champion(1);
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert!(r.lobby().is_some(), "Annie's spells are up");
    let (wakes, captures, published) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= CHAMP_SELECT_WAKES && captures == 0 && published == 0, "champion select: {wakes} wakes");
    e.env.session("Lobby", 2400, 0);
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert!(r.lobby().is_none());
    let (wakes, ..) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 31, "the lobby after champion select: {wakes} wakes");
    // In a game at level 3, the first level read (no wait, as at a restart): the start's looks,
    // each half second while its pick is owed.
    in_game(&mut e.env, 77);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert_eq!(r.status(), Status::InGame);
    let (wakes, ..) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 125, "pick owed: {wakes} wakes");
    // Cards hidden, after the 20 s watch, their pick still owed: a look every 0.5 s (for 2 min
    // after the watch), and no click check (a click can't bring a look sooner at that pace).
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_cards()); // the small game's cards (see `small_no_cards`)
    *ocr.0.borrow_mut() = three_names();
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 25_000);
    assert!(r.game.tracker.hidden());
    let (wakes, captures, _) = a_minute(&mut r, &mut e, t0, &mut at);
    // Measured 150 wakes: 120 looks at 0.5 s and 30 two-second polls, because after the hide's
    // 200 ms looks the looks are off the poll grid; plus 20 %.
    assert!(wakes <= 180 && captures <= 125, "hidden: {wakes} wakes, {captures} captures");
    // Past those 2 min nothing holds (the pick waits for a death): no look, and the click check
    // every 50 ms for a click on the cards back. Measured 1,200 wakes, the polls among them; plus
    // 20 %.
    run_like_app(&mut r, &mut e, t0, &mut at, 60_000);
    assert!(r.game.tracker.hidden());
    let (wakes, captures, _) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 1_440 && captures == 0, "hidden, nothing holding: {wakes} wakes, {captures} captures");
    // The cards come up: no look. The middle one is clicked, the click's look reads them, and they
    // go at once, as a pick makes them.
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(small_cards());
    let captures = e.captures;
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    assert_eq!(e.captures, captures, "nothing holds: no look at the cards back");
    e.env.clicks = vec![MIDDLE_CARD];
    run_like_app(&mut r, &mut e, t0, &mut at, 200);
    assert!(r.game.tracker.cards_up(), "the click's look read them");
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)]);
    let (wakes, captures, _) = a_minute(&mut r, &mut e, t0, &mut at);
    // Alive with nothing owed: after the 4 s of looks that follow the pick, no wake but the 2 s
    // polls. Measured 34 wakes and 5 captures (the last of those 4 s); plus 20 %.
    assert!(wakes <= 41 && captures <= 6, "picked: {wakes} wakes, {captures} captures");
    // Dead for a minute: the panel comes up once and the overlay follows League at its tick.
    e.env.build(3, true);
    let (wakes, captures, published) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(on_screen(&e).is_some_and(|o| o.combo.is_some()), "the panel is up");
    assert!(
        wakes <= DEAD_WAKES && published <= DEAD_PUBLISHED && captures <= DEAD_CAPTURES,
        "dead: {wakes} wakes, {published} published, {captures} captures"
    );
    // Alive at level 7, the next cards up; then League goes behind.
    e.env.build(7, false);
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(small_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert!(r.game.tracker.cards_up() && e.hooked);
    // Behind, the loop keeps the cards' pace with nothing captured: five wakes a second, and the
    // 2 s polls when they fall between them; this first minute also has one wake for the end of
    // the tracker's 15 s after the respawn.
    e.env.window = Some(Window { foreground: false, ..SMALL });
    let (wakes, captures, _) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 331 && captures == 0, "behind: {wakes} wakes, {captures} captures");
    assert!(!e.hooked && on_screen(&e).is_none());
    // Back in front, then Fullscreen, with the cards still up: read within the 10 s of a settings
    // read.
    e.env.window = Some(SMALL);
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(r.game.tracker.cards_up() && e.hooked);
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
    run_like_app(&mut r, &mut e, t0, &mut at, 12_000);
    assert_eq!(r.status(), Status::SetBorderless);
    // In Fullscreen the passes come with the 2 s polls: the settings' read that says Borderless
    // again comes in one, and that pass looks. Measured 30 wakes; plus 20 %.
    let (wakes, captures, _) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= 36 && captures == 0, "Fullscreen: {wakes} wakes, {captures} captures");
    assert!(!e.hooked && on_screen(&e).is_none(), "Fullscreen: the hook is off and the overlay hidden");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_settled_hide_through_a_fight_of_clicks_costs_only_the_polls() {
    // A pick settled at the hide watch's end closes its cards: the hook goes off and the click check stops.
    // Through four minutes of fighting, a left click before every pass (a v0.7.8 PC log's first game had 4.5 min
    // to the next screen), the loop wakes only for the 2 s polls, and nothing is captured past the pick's 4 s.
    let dir = logs_dir("wakes-settled");
    let ocr = Lines(RefCell::new(three_names()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut e = like_app();
    in_game(&mut e.env, 77);
    e.env.build(3, false); // alive, as the answers say: no "can't tell" looks
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_cards());
    let mut at = 0;
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    assert!(r.game.tracker.cards_up() && e.hooked);
    // A popup under the cursor: one look without the cards, then a click on the middle card.
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 250);
    e.env.clicks = vec![MIDDLE_CARD];
    run_like_app(&mut r, &mut e, t0, &mut at, 22_000);
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(2)], "settled");
    assert!(!r.game.tracker.hidden() && !e.hooked, "closed at the settle, the hook off");
    let starts = e.starts;
    // Four minutes of fighting, each a real minute of game time: a left click before every pass, where the middle
    // card was and elsewhere. (`run_like_app` makes at least one pass a call and sleeps the loop's whole wait, so
    // the minute is driven one pass at a time, as `Noted::to` does.)
    for minute in 0..4 {
        let (captures, mut wakes, end) = (e.captures, 0, at + 60_000);
        while at < end {
            e.env.clicks = vec![MIDDLE_CARD, CORNER];
            wakes += run_like_app(&mut r, &mut e, t0, &mut at, 1);
            assert!(!e.hooked, "minute {minute}: the hook stays off");
        }
        let captures = e.captures - captures;
        println!("settled hide, minute {minute}: {wakes} wakes, {captures} captures");
        // The first minute has the rest of the pick's 4 s of looks (measured 4).
        let most = if minute == 0 { 4 } else { 0 };
        assert!(
            wakes <= SETTLED_WAKES && captures <= most,
            "minute {minute}: {wakes} wakes, {captures} captures"
        );
    }
    assert_eq!(e.starts, starts, "never started again");
    // The same cards back, clicked at once. Alive with nothing owed, no look sees them, and the hook is off, so
    // the click isn't heard: the settled pick stands for now.
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(small_cards());
    e.env.clicks = vec![LEFT_CARD];
    let captures = e.captures;
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!((e.captures, r.game.tracker.picks()), (captures, &[Pick::Known(2)][..]));
    // A death: its first look reads them, and that undoes the settled pick. The left card clicked in view is it.
    e.env.build(3, true);
    run_like_app(&mut r, &mut e, t0, &mut at, 4_000);
    assert!(r.game.tracker.cards_up() && e.hooked && r.game.tracker.picks().is_empty());
    e.env.clicks = vec![LEFT_CARD];
    run_like_app(&mut r, &mut e, t0, &mut at, 400);
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    let game = this_game(&dir);
    assert!(game.contains("The same cards are back: that close wasn't a pick"), "{game}");
    assert_eq!(r.game.tracker.picks(), &[Pick::Known(1)]);
    // The game's end: the hide lasted the watch, to its settle.
    e.env.session("EndOfGame", 2400, 77);
    run_like_app(&mut r, &mut e, t0, &mut at, 3_000);
    let game = this_game(&dir);
    assert!(game.contains("Cards hidden: 1 time, 20 s in all, the longest 20 s"), "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wakes in a minute dead: the overlay follows League at its 100 ms tick.
const DEAD_WAKES: usize = 610;
/// Wakes in a minute alive with nothing owed and nothing up, after a pick settled at the hide watch's end: the
/// 2 s polls (measured 30, and 35 in the minute with the last of the pick's looks; plus 20 % of 34, as a pick's
/// minute alive elsewhere here). Before its cards closed at the settle, the click check made it ~1,200.
const SETTLED_WAKES: usize = 41;
/// Overlays published in a minute dead: the panel, once or twice.
const DEAD_PUBLISHED: usize = 2;
/// Captures in a minute dead with nothing owed: the death check's 5 s of looks, measured 10; plus 20 %,
/// a look at either end of the check. Looking as before the triggers, it would make 120.
const DEAD_CAPTURES: usize = 12;
/// The same with a pick owed: a look each half second, as before the triggers, measured 120; plus 5, a
/// look the minute's edges can take in and a few to spare.
const DEAD_OWED_CAPTURES: usize = 125;

#[test]
fn dead_with_two_path_rows_keeps_to_the_dead_budget() {
    let dir = logs_dir("wakes-dead-rows");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(super::tests::path_styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    in_game(&mut e.env, 77);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    e.env.build(3, true);
    let (wakes, captures, published) = a_minute(&mut r, &mut e, t0, &mut at);
    let combo = on_screen(&e).and_then(|o| o.combo.as_ref()).expect("the tracker while dead");
    assert!(combo.expanded && combo.rows.len() == 2, "{combo:?}");
    assert!(
        wakes <= DEAD_WAKES && published <= DEAD_PUBLISHED && captures <= DEAD_OWED_CAPTURES,
        "dead with two rows: {wakes} wakes, {published} published, {captures} captures"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wakes and captures in a minute alive with the compact tracker up. Measured: 600 wakes a minute
/// (the overlay's 100 ms tick), 0 overlays and views published, 1 capture (with nothing owed, the
/// last of the looks after the pick); a pass costs
/// about 41-44 us in debug and 4 us in release on Linux; +20 %, rounded up: for the captures, a look
/// more, as where the minute starts in the pick's 4 s moves it. Looking as before the triggers, they
/// would be about 40.
const ALIVE_COMPACT_WAKES: usize = 720;
const ALIVE_COMPACT_CAPTURES: usize = 2;

#[test]
fn alive_with_the_compact_tracker_up_wakes_ten_times_a_second_and_repaints_nothing() {
    let dir = logs_dir("wakes-compact");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    e.env.lock = Some(lockfile(50_000));
    e.env.session("Lobby", 2400, 0);
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.status(), Status::InLobby);
    // In a game at level 3, the cards up, Mystic Punch clicked, the cards close: its style starts.
    in_game(&mut e.env, 77);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    assert_eq!(r.status(), Status::InGame);
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(small_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    e.env.clicks = vec![LEFT_CARD];
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    e.env.build(3, false);
    run_like_app(&mut r, &mut e, t0, &mut at, 4_000);
    let combo = on_screen(&e).and_then(|o| o.combo.clone()).expect("the compact tracker is up");
    assert!(!combo.expanded && combo.track.is_some(), "{combo:?}");
    let views = e.views;
    let (wakes, captures, published) = a_minute(&mut r, &mut e, t0, &mut at);
    // The overlay's 100 ms tick, and nothing else: no overlay or view published without a change.
    assert!(wakes <= ALIVE_COMPACT_WAKES, "alive with the compact: {wakes} wakes");
    assert_eq!((published, e.views - views), (0, 0), "nothing changed, so nothing repaints");
    assert!(captures <= ALIVE_COMPACT_CAPTURES, "{captures} captures");
    // A change does publish: League's window moves 3 px, and one overlay follows it.
    let published = e.published.len();
    e.env.window = Some(Window { rect: Rect { x: 3, ..SMALL.rect }, ..SMALL });
    run_like_app(&mut r, &mut e, t0, &mut at, 300);
    assert_eq!(e.published.len() - published, 1, "one publish for one move");
    // Dead, then respawned: the tracker expanded, then compact after 15 s, each published once.
    e.env.build(3, true);
    run_like_app(&mut r, &mut e, t0, &mut at, 2_500);
    assert!(on_screen(&e).and_then(|o| o.combo.as_ref()).is_some_and(|c| c.expanded));
    e.env.build(3, false);
    let published = e.published.len();
    run_like_app(&mut r, &mut e, t0, &mut at, 16_000);
    assert!(on_screen(&e).and_then(|o| o.combo.as_ref()).is_some_and(|c| !c.expanded), "compact again");
    assert!(e.published.len() - published <= 2, "the compact once, plus at most a live-number change");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ten seconds into the game, the Start tracker is up within the alive budget: the overlay's tick, no
/// overlay or view published while it stays the same. Measured: 200 wakes and no capture in its
/// first 20 s, a pass about 32 us in debug and 7 us in release on Linux. The whole start bought
/// between two answers takes it down with one publish, back to the compact tracker.
#[test]
fn the_start_tracker_wakes_at_the_overlay_s_tick_and_goes_with_the_last_buy() {
    let dir = logs_dir("wakes-start");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(super::tests::start_styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    e.env.lock = Some(lockfile(50_000));
    e.env.session("Lobby", 2400, 0);
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    // In a game at level 3, the cards up, Mystic Punch clicked, the cards close: its style starts.
    in_game(&mut e.env, 77);
    e.env.running(ms(t0, at), 0.0);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_no_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
    *ocr.0.borrow_mut() = three_names();
    e.env.screen = Some(small_cards());
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    e.env.clicks = vec![LEFT_CARD];
    run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
    e.env.build(3, false);
    // Ten seconds into the game, the Start tracker in the tracker's place.
    run_like_app(&mut r, &mut e, t0, &mut at, 8_000);
    let combo = on_screen(&e).and_then(|o| o.combo.clone()).expect("the Start tracker is up");
    assert_eq!((combo.title.as_str(), combo.expanded), ("Start", true));
    // Twenty seconds up: a third of the alive minute's budget (the captures' rounded up), and nothing
    // repaints.
    let (published, views, captures) = (e.published.len(), e.views, e.captures);
    let wakes = run_like_app(&mut r, &mut e, t0, &mut at, 20_000);
    assert!(wakes <= ALIVE_COMPACT_WAKES / 3, "the Start tracker up: {wakes} wakes");
    assert_eq!(
        (e.published.len() - published, e.views - views),
        (0, 0),
        "nothing changed, so nothing repaints"
    );
    let taken = e.captures - captures;
    assert!(taken <= ALIVE_COMPACT_CAPTURES.div_ceil(3), "{taken} captures");
    // The whole start bought between two answers.
    let published = e.published.len();
    e.env.build_with(3, false, &[(1056, 1), (1042, 1), (1042, 1)]);
    run_like_app(&mut r, &mut e, t0, &mut at, 2_500);
    let combo = on_screen(&e).and_then(|o| o.combo.clone()).expect("the compact tracker");
    assert_eq!((combo.title.as_str(), combo.expanded), ("Punch loop", false));
    assert_eq!(e.published.len() - published, 1, "one publish to take it down");
    // Then a minute alive as before.
    let (wakes, captures, published) = a_minute(&mut r, &mut e, t0, &mut at);
    assert!(wakes <= ALIVE_COMPACT_WAKES && published == 0, "after: {wakes} wakes, {published} published");
    assert!(captures <= ALIVE_COMPACT_CAPTURES, "{captures} captures");
    let game = this_game(&dir);
    assert_eq!(game.matches("Start: Doran's Ring, Dagger ×2").count(), 1, "{game}");
    assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One pass of a scripted game: when, whether it captured, whether the cards were up or hidden before it,
/// whether you were alive with nothing owed as it looked, and the picks recorded after it.
struct Pass {
    at: u64,
    looked: bool,
    cards: bool,
    alive_owing_none: bool,
    picks: usize,
}

/// A scripted game's clock, `at` ms after `t0`, and its passes.
struct Noted {
    t0: Instant,
    at: u64,
    passes: Vec<Pass>,
}

impl Noted {
    /// One pass as `run` makes it, noted.
    fn pass(&mut self, r: &mut Runner, e: &mut Counted) {
        let (at, captures) = (self.at, e.captures);
        let cards = r.game.tracker.cards_up() || r.game.tracker.hidden();
        run_like_app(r, e, self.t0, &mut self.at, 1);
        let level = r.watcher.game().map_or(0, |g| g.level);
        let alive_owing_none = r.dead(ms(self.t0, at)) == Some(false) && r.owed(level) == 0;
        let picks = r.game.tracker.picks().len();
        self.passes.push(Pass { at, looked: e.captures > captures, cards, alive_owing_none, picks });
    }

    /// The passes to `until` ms.
    fn to(&mut self, r: &mut Runner, e: &mut Counted, until: u64) {
        while self.at < until {
            self.pass(r, e);
        }
    }

    /// The passes until `done` holds, at most to `cap` ms: the time of the pass that made it hold. A game
    /// that never gets there fails here, with the times, rather than running on.
    fn until(
        &mut self,
        r: &mut Runner,
        e: &mut Counted,
        cap: u64,
        what: &str,
        done: impl Fn(&Runner) -> bool,
    ) -> u64 {
        let from = self.at;
        while !done(r) {
            assert!(self.at < cap, "no {what} from {from} ms to {cap} ms");
            self.pass(r, e);
        }
        self.passes.last().map_or(self.at, |p| p.at)
    }

    /// The card at `click` picked: clicked with the cards up, then the cards gone. The time of the pass that
    /// recorded the pick.
    fn picked(&mut self, r: &mut Runner, e: &mut Counted, ocr: &Lines, click: (i32, i32)) -> u64 {
        assert!(r.game.tracker.cards_up());
        let picks = r.game.tracker.picks().len();
        e.env.clicks = vec![click];
        self.to(r, e, self.at + 500);
        cards_gone(e, ocr);
        self.until(r, e, self.at + 3_000, "pick", |r| r.game.tracker.picks().len() > picks)
    }

    /// The times of the passes that recorded a pick.
    fn picks(&self) -> Vec<u64> {
        self.passes.windows(2).filter(|w| w[1].picks > w[0].picks).map(|w| w[1].at).collect()
    }
}

/// The small game's cards up, reading `names` from the left.
fn cards_reading(e: &mut Counted, ocr: &Lines, names: [&str; 3]) {
    *ocr.0.borrow_mut() = names.iter().zip([0.26, 0.5, 0.74]).map(|(name, x)| line(name, x)).collect();
    e.env.screen = Some(small_cards());
}

/// The cards gone from the small game's screen.
fn cards_gone(e: &mut Counted, ocr: &Lines) {
    ocr.0.borrow_mut().clear();
    e.env.screen = Some(small_no_cards());
}

/// A game's end line's looks, part by part: each trigger's in `Trigger::ALL`'s order, then the cards up.
fn end_line_looks(line: &str) -> Vec<u32> {
    let names = Trigger::ALL.map(Trigger::name).into_iter().chain(["cards up"]);
    let parts = line.split_once(": ").map_or("", |(_, parts)| parts).split("; ");
    let looks = names.zip(parts).map(|(name, part)| {
        let n = part.strip_prefix(name).and_then(|n| n.trim_start().split([' ', ',']).next()?.parse().ok());
        n.unwrap_or_else(|| panic!("no looks for {name} in {line}"))
    });
    let looks: Vec<u32> = looks.collect();
    // A part missing at the end: the zip stops at the shorter list.
    assert_eq!(looks.len(), Trigger::ALL.len() + 1, "{line}");
    looks
}

#[test]
fn a_scripted_game_makes_under_250_captures_without_cards_and_reads_every_screen() {
    let dir = logs_dir("looks");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, soak_pack(), &dir, t0);
    let mut e = like_app();
    let mut g = Noted { t0, at: 0, passes: vec![] };
    // A real start: level 1 at 0 s, alive, League in front with no cards.
    in_game(&mut e.env, 77);
    e.env.build(1, false);
    e.env.window = Some(SMALL);
    e.env.screen = Some(small_no_cards());
    g.to(&mut r, &mut e, 10_000);
    // Level 3 at 10 s, its cards at 19 s, the middle one picked.
    e.env.build(3, false);
    g.to(&mut r, &mut e, 19_000);
    cards_reading(&mut e, &ocr, ["Mystic Punch", "Sneakerhead", "Symphony of War"]);
    g.until(&mut r, &mut e, 19_600, "read", |r| r.game.tracker.cards_up());
    let first = g.picked(&mut r, &mut e, &ocr, MIDDLE_CARD);
    // An extra screen a second after that pick, nothing owed, hidden with no click and back 30 s on: read
    // within 1.5 s of its return, and its left card picked alive.
    let extra = ["Blade Waltz", "Goliath", "Firebrand"];
    g.to(&mut r, &mut e, first + 1_000);
    cards_reading(&mut e, &ocr, extra);
    g.until(&mut r, &mut e, first + 2_000, "read", |r| r.game.tracker.cards_up());
    cards_gone(&mut e, &ocr);
    g.until(&mut r, &mut e, first + 4_000, "hide", |r| r.game.tracker.hidden());
    let hidden = r.game.hidden_at.expect("hidden").saturating_duration_since(t0).as_millis() as u64;
    g.to(&mut r, &mut e, hidden + 30_000);
    cards_reading(&mut e, &ocr, extra);
    let read = g.until(&mut r, &mut e, hidden + 32_000, "read", |r| r.game.tracker.cards_up());
    assert!(read <= hidden + 31_500, "read {} ms after its return", read - hidden - 30_000);
    g.picked(&mut r, &mut e, &ocr, LEFT_CARD);
    // The rest of 20 min: levels up alive; pick levels 7, 11 and 15 out of base, each one's cards at the
    // death after it, 3 s in; 12 deaths of 20 s, with a level-up 10 s into the fourth.
    let levels = [(70, 4), (120, 5), (170, 6), (225, 7), (300, 8), (420, 9), (475, 10), (600, 11)]
        .into_iter()
        .chain([(660, 12), (730, 13), (820, 14), (960, 15), (1_040, 16), (1_120, 17)]);
    let deaths = [240, 315, 390, 465, 540, 615, 690, 765, 840, 915, 990, 1_065];
    let screens = [
        (240, ["Goliath", "Mystic Punch", "Symphony of War"], LEFT_CARD),
        (615, ["Sneakerhead", "Firebrand", "Blade Waltz"], MIDDLE_CARD),
        (990, ["Symphony of War", "Blade Waltz", "Mystic Punch"], RIGHT_CARD),
    ];
    let mut steps: Vec<(u64, i64, Option<bool>)> =
        levels.map(|(s, level)| (s * 1_000, level, None)).collect();
    steps.extend(
        deaths.into_iter().flat_map(|s| [(s * 1_000, 0, Some(true)), (s * 1_000 + 20_000, 0, Some(false))]),
    );
    steps.sort_by_key(|(at, ..)| *at);
    let (mut level, mut dead) = (3, false);
    for (at, to, died) in steps {
        g.to(&mut r, &mut e, at);
        (level, dead) = (if to > 0 { to } else { level }, died.unwrap_or(dead));
        e.env.build(level, dead);
        if let Some((_, names, click)) = screens.iter().find(|(s, ..)| died == Some(true) && s * 1_000 == at)
        {
            g.to(&mut r, &mut e, at + 3_000);
            cards_reading(&mut e, &ocr, *names);
            g.until(&mut r, &mut e, at + 4_000, "read", |r| r.game.tracker.cards_up());
            g.picked(&mut r, &mut e, &ocr, *click);
        }
    }
    g.to(&mut r, &mut e, 1_200_000);
    // Every screen read, each pick recorded, four of them the levels'.
    let picks = [Pick::Known(2), Pick::Known(4), Pick::Known(5), Pick::Known(6), Pick::Known(1)];
    assert_eq!((r.game.tracker.picks(), r.regular_picks()), (&picks[..], 4), "{}", this_game(&dir));
    let captures = e.captures;
    e.env.session("EndOfGame", 2400, 77);
    run_like_app(&mut r, &mut e, t0, &mut g.at, 2_100);
    assert!(r.watcher.game().is_none(), "the game ended");
    // The looks without cards (all of them but the cards up's) stay under 250, and the end line counts every
    // capture.
    let game = this_game(&dir);
    let line = game.lines().find_map(|l| l.split_once("Card reader in ")).map_or("", |(_, line)| line);
    let looks = end_line_looks(line);
    let without = looks[..Trigger::ALL.len()].iter().sum::<u32>();
    assert!(without < 250, "{without} looks without cards: {line}");
    assert_eq!(looks.iter().sum::<u32>() as usize, captures, "{line}");
    assert_eq!(looks[Trigger::CantTell as usize], 0, "Augur could always tell: {line}");
    assert!(!game.contains("Cards at a death with nothing owed"), "{game}");
    // Alive with nothing owed and no cards up or hidden, a look comes only in a pick's 4 s.
    let picked = g.picks();
    let alive: Vec<u64> =
        g.passes.iter().filter(|p| p.looked && !p.cards && p.alive_owing_none).map(|p| p.at).collect();
    let outside: Vec<&u64> =
        alive.iter().filter(|at| !picked.iter().any(|p| (*p..p + 4_000).contains(at))).collect();
    assert!(
        !alive.is_empty() && outside.is_empty(),
        "looks {alive:?} alive with nothing owed, picks {picked:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn half_an_hour_without_a_client_then_in_the_lobby_publishes_nothing() {
    let dir = logs_dir("soak-idle");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = like_app();
    let mut at = 0;
    let wakes = run_like_app(&mut r, &mut e, t0, &mut at, 30 * 60_000);
    assert!(wakes <= 30 * 13, "{wakes} wakes");
    assert_eq!((e.published.len(), e.views), (0, 1), "the view once, at the first pass");
    e.env.lock = Some(lockfile(50_000));
    e.env.session("Lobby", 2400, 0);
    let wakes = run_like_app(&mut r, &mut e, t0, &mut at, 30 * 60_000);
    assert!(wakes <= 30 * 31, "{wakes} wakes");
    assert_eq!(r.status(), Status::InLobby);
    assert_eq!((e.published.len(), e.views), (0, 2), "the view once more, for the lobby");
    assert_eq!(e.captures, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Run as `run` does until `done`, for at most `millis`. Whether it came.
fn run_like_app_until(
    r: &mut Runner,
    e: &mut Counted,
    t0: Instant,
    at: &mut u64,
    millis: u64,
    done: impl Fn(&Runner, &Counted) -> bool,
) -> bool {
    let until = *at + millis;
    while *at < until && !done(r, e) {
        run_like_app(r, e, t0, at, 1);
    }
    done(r, e)
}

/// Card reasons at `version`, with one line, which names the version: why Blade Waltz (4) is strong
/// on Annie (1).
fn reasons(version: u64) -> Reasons {
    Reasons {
        schema: 1,
        version,
        strings: vec![reason(version)],
        strong: [(1, [(4, 0)].into_iter().collect())].into_iter().collect(),
        ..Reasons::default()
    }
}

fn reason(version: u64) -> String {
    format!("Reason {version} for Blade Waltz")
}

#[test]
fn fifty_games_moving_fullscreen_and_swapping() {
    let dir = logs_dir("soak-moves");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, soak_pack(), &dir, t0).with_spells(super::tests::spells_of);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    r.swap_reasons(reasons(0), "built in");
    let mut why = reason(0);
    let mut e = like_app();
    e.env.client = Some(super::tests::CLIENT_WINDOW);
    e.env.lock = Some(lockfile(50_000));
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    e.env.session("Lobby", 2400, 0);
    let mut at = 0;
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    assert_eq!(r.status(), Status::InLobby);
    let offered = vec![line("Mystic Punch", 0.26), line("Blade Waltz", 0.5), line("Symphony of War", 0.74)];
    for g in 0..50u64 {
        // A Mayhem champion select before each game: Annie, a reroll to Zed every 3rd game, and a
        // dodge back to the lobby every 4th, then a second champion select. Each champion shown is
        // published once, and each time the spells go; the client window is read only while they
        // show.
        let (lobbies, reads) = (e.lobbies.len(), e.client_reads);
        e.env.session("ChampSelect", 2400, 0);
        e.env.champion(1);
        run_like_app(&mut r, &mut e, t0, &mut at, 3_000);
        assert_eq!(r.lobby().map(|l| l.spells.champion), Some("Annie".into()), "game {g}");
        let mut expected = 1;
        if g % 3 == 0 {
            e.env.champion(2);
            run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
            assert_eq!(r.lobby().map(|l| l.spells.champion), Some("Zed".into()), "game {g}: rerolled");
            expected += 1;
        }
        if g % 4 == 0 {
            e.env.session("Lobby", 2400, 0);
            run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
            assert!(r.lobby().is_none(), "game {g}: dodged");
            let read = e.client_reads;
            run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
            assert_eq!(e.client_reads, read, "game {g}: no client-window reads without the spells");
            e.env.session("ChampSelect", 2400, 0);
            e.env.champion(1);
            run_like_app(&mut r, &mut e, t0, &mut at, 3_000);
            assert!(r.lobby().is_some(), "game {g}: the second champion select");
            expected += 2;
        }
        assert!(e.client_reads > reads, "game {g}: the client window is followed");
        e.env.asked.clear();
        let (published, captures) = (e.published.len(), e.captures);
        // A new spot each game, every other one on a monitor left of the main one.
        let x = (g as i32 * 37) % 900 - if g % 2 == 1 { 1920 } else { 0 };
        let mut window =
            Window { rect: Rect { x, y: (g as i32 * 23) % 400, ..SMALL.rect }, foreground: true };
        e.env.window = Some(window);
        e.env.screen = Some(small_no_cards());
        // Even games take Mystic Punch (left), which starts Punch loop; odd ones Blade Waltz
        // (middle), which starts no style.
        let id = 2000 + g as i64;
        let (pick, aim, title) =
            if g % 2 == 0 { (1, LEFT_CARD, "Punch loop") } else { (4, MIDDLE_CARD, "Core build") };
        history(&mut e.env, id, &[pick]);
        e.env.session("InProgress", 2400, id);
        e.env.build(1, false);
        run_like_app(&mut r, &mut e, t0, &mut at, 2_500);
        assert_eq!(r.status(), Status::InGame, "game {g}");
        // The game loads: the spells go, once, and the client window is no longer read.
        assert!(r.lobby().is_none(), "game {g}");
        assert_eq!(e.lobbies.len() - lobbies, expected + 1, "game {g}: {:?}", &e.lobbies[lobbies..]);
        assert_eq!(e.lobbies.last(), Some(&None), "game {g}");
        let reads = e.client_reads;
        if g % 4 == 1 {
            // League is slow to answer for two polls: the game goes on.
            e.env.timed_out = vec![SESSION.into(), LIVE_DATA.into(), GAME_SETTINGS.into()];
            run_like_app(&mut r, &mut e, t0, &mut at, 4_000);
            e.env.timed_out.clear();
            run_like_app(&mut r, &mut e, t0, &mut at, 500);
            assert_eq!(r.status(), Status::InGame, "game {g}: slow answers ended the game");
        }
        if g % 3 == 0 {
            // The startup update, as it sends its two messages: the pack, then the rest.
            r.take(FromUpdate::Pack(soak_pack(), Outcome::Updated));
            let styles = augur_core::styles::Refreshed {
                styles: super::tests::styles(),
                icons: None,
                outcome: Outcome::Updated,
                warnings: vec![],
            };
            let reasons_outcome = Outcome::Updated;
            r.take(FromUpdate::Rest(Updated {
                styles,
                reasons: reasons(g + 1),
                reasons_outcome,
                reasons_note: None,
                offline: false,
                timed_out: false,
            }));
            why = reason(g + 1);
        }
        // Level 3 (the next 2 s poll reads it), then the cards come up: read at the next look, half a
        // second at most. The game read level 1 first, a real start: its looks begin 5 s after level 3's
        // answer, so the cards come after that.
        e.env.build(3, false);
        run_like_app(&mut r, &mut e, t0, &mut at, 2_500 + START_WAIT.as_millis() as u64);
        *ocr.0.borrow_mut() = offered.clone();
        e.env.screen = Some(small_cards());
        let up = run_like_app_until(&mut r, &mut e, t0, &mut at, 600, |r, _| r.game.tracker.cards_up());
        assert!(up && e.hooked, "game {g}");
        let game = this_game(&dir);
        let cards = format!(
            "Cards: S Mystic Punch, unlocks Punch loop | A Blade Waltz, {why} | few games Symphony of War"
        );
        assert!(game.contains(&cards), "game {g}: {cards:?} in\n{game}");
        // League's window moves a little, five times: the marks follow.
        for _ in 0..5 {
            window.rect.x += 3;
            e.env.window = Some(window);
            run_like_app(&mut r, &mut e, t0, &mut at, 300);
        }
        assert_eq!(on_screen(&e).map(|o| (o.client, o.cards.len())), Some((window.rect, 3)), "game {g}");
        if g % 5 == 0 {
            // Fullscreen for 12 s with the cards up, then Borderless again.
            let (left, card) = (at + 12_000, (window.rect.x + MIDDLE_CARD.0, window.rect.y + MIDDLE_CARD.1));
            e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
            let fullscreen = |r: &Runner, _: &Counted| r.status() == Status::SetBorderless;
            assert!(run_like_app_until(&mut r, &mut e, t0, &mut at, 12_000, fullscreen), "game {g}");
            let captures = e.captures;
            e.env.clicks = vec![card];
            let rest = left.saturating_sub(at);
            run_like_app(&mut r, &mut e, t0, &mut at, rest);
            assert!(on_screen(&e).is_none() && r.status() == Status::SetBorderless, "game {g}");
            assert!(!e.hooked && e.env.clicks.is_empty(), "game {g}: the hook is off and its click dropped");
            assert_eq!(e.captures, captures, "game {g}: nothing captured in Fullscreen");
            e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
            let reading = |r: &Runner, _: &Counted| r.status() == Status::ReadingCards;
            assert!(run_like_app_until(&mut r, &mut e, t0, &mut at, 12_000, reading), "game {g}");
            run_like_app(&mut r, &mut e, t0, &mut at, 300);
            assert!(e.hooked && on_screen(&e).is_some(), "game {g}: back with the cards");
        }
        // A click on the moved window's card, then the cards close.
        e.env.clicks = vec![(window.rect.x + aim.0, window.rect.y + aim.1)];
        run_like_app(&mut r, &mut e, t0, &mut at, 600);
        ocr.0.borrow_mut().clear();
        e.env.screen = Some(small_no_cards());
        run_like_app(&mut r, &mut e, t0, &mut at, 1_500);
        assert_eq!(r.game.tracker.picks(), &[Pick::Known(pick)], "game {g}");
        // One click counted: none from Fullscreen.
        let game = this_game(&dir);
        assert_eq!(game.matches("Clicked card").count(), 1, "game {g}:\n{game}");
        assert!(!game.contains("stays chosen"), "game {g}:\n{game}");
        // Dead (the next 2 s poll tells): the tracker expanded, the style's or the core build.
        e.env.build(3, true);
        run_like_app(&mut r, &mut e, t0, &mut at, 2_500);
        let panel = on_screen(&e).and_then(|o| o.combo.clone());
        assert_eq!(panel.as_ref().map(|p| (p.title.as_str(), p.expanded)), Some((title, true)), "game {g}");
        if g % 7 == 0 {
            // Data swapped in while the panel is up: it stays as it is.
            let published = e.published.len();
            r.swap_pack(soak_pack(), "Updated");
            r.swap_styles(super::tests::styles(), "refresh: Updated", &[]);
            run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
            assert_eq!(e.published.len(), published, "game {g}");
            assert_eq!(on_screen(&e).and_then(|o| o.combo.clone()), panel, "game {g}");
        }
        // Respawned: still expanded for 15 s, then the compact while the style's goal runs, else
        // nothing.
        e.env.build(3, false);
        run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
        let shown = on_screen(&e).and_then(|o| o.combo.as_ref().map(|c| c.expanded));
        assert_eq!(shown, Some(true), "game {g}: respawned");
        run_like_app(&mut r, &mut e, t0, &mut at, AFTER_RESPAWN.as_millis() as u64);
        let compact = on_screen(&e).and_then(|o| o.combo.as_ref().map(|c| c.expanded));
        assert_eq!(compact, (g % 2 == 0).then_some(false), "game {g}: respawned");
        // The game ends; the match history has it at the first try.
        e.env.session("EndOfGame", 2400, id);
        run_like_app(&mut r, &mut e, t0, &mut at, 7_000);
        e.env.session("Lobby", 2400, 0);
        run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
        assert!(r.history.is_none(), "game {g}: checked");
        assert_eq!(e.client_reads, reads, "game {g}: no client-window reads in or after the game");
        assert!(
            r.lobby().is_none() && r.spells.is_none() && r.client.is_none() && r.set.is_none(),
            "game {g}"
        );
        assert_eq!(e.lobby_shown, Some(None), "game {g}: nothing about the lobby is left");
        assert!(r.game.tracker.picks().is_empty() && !r.game.tracker.cards_up(), "game {g}");
        assert!(!e.hooked && e.env.clicks.is_empty() && r.game.bands_saved <= BANDS_PER_GAME, "game {g}");
        assert_eq!(count(&dir, "band-"), 0, "game {g}");
        assert_eq!(count(&dir, "game-"), 0, "game {g}");
        let game = this_game(&dir);
        assert!(game.contains(&format!("Pick check, game {id}: 1 of 1 picks match")), "game {g}:\n{game}");
        if g % 4 == 1 {
            assert_eq!(game.matches("took over 0.75 s").count(), 1, "game {g}:\n{game}");
        }
        // The logs folder holds only augur.log: no field file, since the game sends no augment field.
        let files = files_in(&dir);
        assert!(files.iter().all(|(name, _)| ours(name)), "game {g}: {files:?}");
        assert_eq!(names_in(&dir), ["augur.log"], "game {g}: {files:?}");
        // What a game costs, the ones with Fullscreen the most: 9 to 13 overlays published, 48 to 72
        // requests to the local APIs (one a game reads the client's version) and 35 to 84 captures
        // (the start's looks until the cards, the cards', 4 s after the pick and the death's 5 s).
        let requests = e.env.asked.iter().filter(|a| *a != "capture").count();
        let (published, captures) = (e.published.len() - published, e.captures - captures);
        assert!(published <= 14, "game {g}: {published} overlays published");
        assert!(requests <= 74, "game {g}: {requests} requests");
        assert!(captures <= 88, "game {g}: {captures} captures");
    }
    // The hook came on with each game's cards, and again after each Fullscreen.
    assert_eq!((e.starts, e.stops), (60, 60));
    no_api_trouble(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fifty_games_with_a_small_log_cap_keep_augur_log_and_its_three_old_copies() {
    let dir = logs_dir("soak-rollover");
    // Under one game's lines: augur.log rolls over in every game.
    const CAP: u64 = 500;
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0).with_log_cap(CAP);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = like_app();
    e.env.lock = Some(lockfile(50_000));
    e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
    e.env.session("Lobby", 2400, 0);
    e.env.window = Some(SMALL);
    let mut at = 0;
    run_like_app(&mut r, &mut e, t0, &mut at, 5_000);
    let mut rolled = 0;
    for g in 0..50u64 {
        let id = 3000 + g as i64;
        history(&mut e.env, id, &[2]);
        e.env.session("InProgress", 2400, id);
        e.env.build(3, false);
        e.env.screen = Some(small_no_cards());
        run_like_app(&mut r, &mut e, t0, &mut at, 2_500);
        if g == 0 {
            // The line the roll-over check below looks for is written at the game's start.
            let part = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
            let start = part("augur.log") + &part("augur.old.log") + &part("augur.old-2.log");
            assert!(start.contains("Mayhem game started"), "the first game's start:\n{start}");
        }
        *ocr.0.borrow_mut() = three_names();
        e.env.screen = Some(small_cards());
        run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![MIDDLE_CARD];
        run_like_app(&mut r, &mut e, t0, &mut at, 600);
        ocr.0.borrow_mut().clear();
        e.env.screen = Some(small_no_cards());
        run_like_app(&mut r, &mut e, t0, &mut at, 1_500);
        e.env.build(3, true);
        run_like_app(&mut r, &mut e, t0, &mut at, 1_500);
        e.env.build(3, false);
        run_like_app(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.session("EndOfGame", 2400, id);
        run_like_app(&mut r, &mut e, t0, &mut at, 7_000);
        e.env.session("Lobby", 2400, 0);
        run_like_app(&mut r, &mut e, t0, &mut at, 2_000);
        assert!(r.history.is_none(), "game {g}: checked");
        let files = files_in(&dir);
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let read_or_empty = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        for (name, _) in &files {
            assert!(ours(name) && !name.starts_with("band-"), "game {g}: {name}");
            if name.starts_with("live-fields-") {
                // Not a log: written once, whole.
                continue;
            }
            // A file rolls over at the first line after it reaches the cap: all but its last line fit.
            let text = read(name);
            let last = text.trim_end_matches('\n').rsplit('\n').next().unwrap_or("");
            assert!(
                text.len().saturating_sub(last.len() + 1) < CAP as usize,
                "game {g}: {name} has {} bytes",
                text.len()
            );
        }
        // The newest lines are in the file being written, not in its last part.
        let augur = read("augur.log");
        assert!(augur.ends_with(" Status: In lobby\n"), "game {g}: augur.log:\n{augur}");
        let all =
            ["augur.old-3.log", "augur.old-2.log", "augur.old.log"].map(read_or_empty).concat() + &augur;
        assert!(
            all.contains(&format!("Pick check, game {id}: 1 of 1 picks match")),
            "game {g}: the pick check:\n{all}"
        );
        // A game writes more than the cap after it starts, so augur.log rolled over after its start
        // line. (Its last part's text can't tell: in the same second, two games' last parts can match.)
        rolled += usize::from(!augur.contains("Mayhem game started"));
        assert!(read("augur.old.log").len() >= CAP as usize, "game {g}: augur.log's last part is a full one");
        // Three old copies at most (all three from the third game on: each game rolls over), never a fourth.
        let olds = files.iter().filter(|(n, _)| n.starts_with("augur.old")).count();
        assert!(olds <= 3 && (g < 2 || olds == 3), "game {g}: {files:?}");
        assert!(!dir.join("augur.old-4.log").exists(), "game {g}");
    }
    assert_eq!(rolled, 50, "augur.log rolled over in every game");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `soak_pack()` with `bench_pack()`'s champions, Kayle (10) and Zed (238) besides Annie, and
/// their win rates, so the bench is labelled in champion select.
fn bench_soak_pack() -> DataPack {
    let (mut pack, bench) = (soak_pack(), bench_pack());
    (pack.champions, pack.champion_rates) = (bench.champions, bench.champion_rates);
    pack
}

/// A full bench: Kayle and Zed, and eight champions the pack doesn't have (no labels for them).
const FULL_BENCH: [i64; 10] = [10, 238, 91, 32, 83, 84, 31, 78, 79, 62];

/// A Mayhem champion select on the League client for 3 s: you hold Annie (1), with `FULL_BENCH`
/// on the bench. With `reroll`, then 2 s more after a reroll to champion 2 (the tests' spells call
/// it Zed), the bench kept.
fn a_champion_select(r: &mut Runner, e: &mut Counted, t0: Instant, at: &mut u64, reroll: bool) {
    e.env.session("ChampSelect", 2400, 0);
    e.env.benched(1, &FULL_BENCH);
    run_like_app(r, e, t0, at, 3_000);
    assert_eq!(r.lobby().map(|l| l.spells.champion), Some("Annie".into()), "Annie's spells");
    assert!(on_screen(e).is_some_and(|o| !o.bench.is_empty()), "the bench labelled");
    if reroll {
        e.env.benched(2, &FULL_BENCH);
        run_like_app(r, e, t0, at, 2_000);
        assert_eq!(r.lobby().map(|l| l.spells.champion), Some("Zed".into()), "rerolled");
    }
}

/// The twelve games of `the_loop_s_heap_is_flat_over_twelve_games`, each after a champion select
/// with the spells window's spells and the bench labelled (a reroll every other game), and each
/// followed in the lobby by the pack, the play styles and the card reasons swapped for a refresh's
/// and the options changed: the bytes the loop holds at each game's end don't grow. It would catch
/// the loop keeping an old pack, style list or reasons, champion select's spells or bench kept past
/// its end, and a look kept per options change.
#[test]
fn the_loop_s_heap_is_flat_over_twelve_games_with_champion_select_swaps_and_options() {
    let dir = logs_dir("heap-swaps");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, bench_soak_pack(), &dir, t0).with_spells(super::tests::spells_of);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    r.swap_reasons(reasons(0), "built in");
    let mut e = Counted { shown: Some(Overlay::default()), lobby_shown: Some(None), ..with_memory() };
    see_gl_windows(&mut r, &mut e);
    e.env.client = Some(super::tests::CLIENT_WINDOW);
    let (cards, w, h) = capture_of(&screen_sized(480, 270, true));
    let empty = capture_of(&screen_sized(480, 270, false)).0;
    let rerolled = retitled(&cards, w, h, 255);
    let tried = Choice { card_size: 80, card_look: CardLook::Clean, ..Choice::default() };
    let mut at = 0;
    // Made up front: its own growth would count.
    let mut held = Vec::with_capacity(12);
    e.env.lock = Some(lockfile(50_000));
    for g in 0..12u64 {
        a_champion_select(&mut r, &mut e, t0, &mut at, g % 2 == 1);
        e.env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        let id = 1000 + g as i64;
        e.env.session("InProgress", 2400, id);
        e.env.build(3, false);
        e.env.window = Some(SMALL);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        assert!(r.lobby().is_none(), "game {g}: champion select's spells went");
        *ocr.0.borrow_mut() = three_names();
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![MIDDLE_CARD];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        e.env.build(7, false);
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Goliath", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        *ocr.0.borrow_mut() =
            vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5), line("Firebrand", 0.74)];
        e.env.screen = Some(rerolled.clone());
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.clicks = vec![LEFT_CARD, CORNER];
        run_for(&mut r, &mut e, t0, &mut at, 1_000);
        e.env.screen = Some(empty.clone());
        run_for(&mut r, &mut e, t0, &mut at, 3_000);
        e.env.build(11, true);
        *ocr.0.borrow_mut() = vec![line("Shop", 0.5)];
        e.env.screen = Some(cards.clone());
        run_for(&mut r, &mut e, t0, &mut at, 5_000);
        e.env.screen = Some(empty.clone());
        e.env.build(11, false);
        run_for(&mut r, &mut e, t0, &mut at, 20_000);
        e.env.session("EndOfGame", 2400, id);
        run_for(&mut r, &mut e, t0, &mut at, 7_100);
        history(&mut e.env, id, &[2, 4]);
        run_for(&mut r, &mut e, t0, &mut at, 15_000);
        e.env.session("Lobby", 2400, 0);
        run_for(&mut r, &mut e, t0, &mut at, 4_000);
        assert!(r.history.is_none(), "game {g}: the check finished");
        // In the lobby: a refresh's pack, play styles and card reasons (two versions in turn, so
        // what's held repeats), and the options changed in turn.
        r.swap_pack(bench_soak_pack(), "Updated");
        r.swap_styles(super::tests::styles(), "refresh: Updated", &[]);
        r.swap_reasons(reasons(g % 2), "refresh: Updated");
        r.set_choice(if g % 2 == 0 { tried } else { Choice::default() });
        run_for(&mut r, &mut e, t0, &mut at, 2_000);
        // The fake's own records, which grow with every request: not the loop's.
        e.env.lcu.remove(&format!("/lol-match-history/v1/games/{id}"));
        (e.env.asked, e.published, e.lobbies, e.env.spans) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        held.push(crate::heap::live());
    }
    // From the 4th game's end (`held[3]`) on: by then both reasons' versions and both options are
    // made once. Measured flat to 2 B, from the 1st game's end (a debug build, about 1 s); the test's
    // own data, so a data release can't move it. A full bench kept per champion select is 80 B
    // a game.
    let grew = held[11] - held[3];
    assert!(grew <= 256, "{grew} more bytes held after game 12 than after game 4: {held:?}");
    // Each champion select's end made a window, booked before its game.
    let text = read_log(&dir, "augur.log");
    let made: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("GL driver memory, before game"))
        .filter_map(|l| l.split("with windows made ").nth(1)?.split(" (").nth(1)?.split(" in ").next())
        .collect();
    assert_eq!(made, ["1"; 12], "{text}");
    gl_lines_say_their_reads(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Eight hours and a minute in the lobby, paced as `run` paces it, with the system's memory and
/// the GL driver's to say: the loop holds nothing more from the 1st hour's end on; it says the idle
/// line at 5 min and at each hour, nine in all, each with its GL line; augur.log grows by those
/// lines only; each hour keeps the lobby's pace; and nothing is captured or published. It would
/// catch the loop keeping something per pass, per read or per idle mark, idle lines off their
/// schedule, and augur.log growing in an idle client. Measured: 0 B more at every hour's end, two
/// lines an hour (725 and 385 bytes, 1,107 to 1,110 in all), 1,800 wakes an hour (a debug build,
/// 0.3 s). 64 B kept a mark is 512 B by 8 h.
#[test]
fn eight_hours_in_the_lobby_hold_nothing_new_and_say_nine_idle_lines() {
    let dir = logs_dir("soak-eight-hours");
    let ocr = Lines(RefCell::new(vec![]));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    r.swap_styles(super::tests::styles(), "built in", &[]);
    let mut e = Counted { shown: Some(Overlay::default()), lobby_shown: Some(None), ..with_memory() };
    see_gl_windows(&mut r, &mut e);
    e.env.lock = Some(lockfile(50_000));
    e.env.session("Lobby", 2400, 0);
    let mut at = 0;
    // Made up front: their own growth would count. Read at each hour's end, then at 8 h 1 min:
    // the lobby's 2 s polls land on each hour, so the hour's mark is said just after its reading.
    let (mut held, mut log, mut wakes) =
        (Vec::with_capacity(9), Vec::with_capacity(9), Vec::with_capacity(9));
    for hour in 0..9 {
        let millis = if hour < 8 { 60 * 60_000 } else { 60_000 };
        wakes.push(run_like_app(&mut r, &mut e, t0, &mut at, millis));
        assert_eq!(r.status(), Status::InLobby);
        assert!(e.published.is_empty() && e.lobbies.is_empty(), "hour {hour}: published");
        // The fake's own records, which grow with every request: not the loop's.
        (e.env.asked, e.published, e.lobbies, e.env.spans) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        held.push(crate::heap::live());
        log.push(read_log(&dir, "augur.log").len());
    }
    let text = read_log(&dir, "augur.log");
    let idle: Vec<&str> = text.lines().filter(|l| l.contains("Idle for ")).collect();
    let marks: Vec<&str> =
        idle.iter().filter_map(|l| l.split("Idle for ").nth(1)?.split(':').next()).collect();
    assert_eq!(
        marks,
        ["5 min", "60 min", "120 min", "180 min", "240 min", "300 min", "360 min", "420 min", "480 min"],
        "{text}"
    );
    // After the 1st hour's end, the 1 h to 8 h marks' lines, each with its GL line, and nothing else.
    let after: Vec<&str> = text[log[0]..].lines().collect();
    assert!(
        after.len() == 16
            && after.iter().step_by(2).all(|l| l.contains("Idle for "))
            && after.iter().skip(1).step_by(2).all(|l| l.contains("GL driver memory, idle to ")),
        "augur.log after the 1st hour: {after:?}"
    );
    gl_lines_say_their_reads(&dir);
    // And those two lines only, in bytes: 1,110 an hour at most measured.
    let bytes: Vec<usize> = log.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(bytes.iter().all(|&b| b <= 1_120), "augur.log bytes an hour: {bytes:?}");
    assert!(wakes[..8].iter().all(|&n| n <= 60 * 31), "wakes an hour: {wakes:?}");
    assert_eq!(e.captures, 0);
    let grew = held[8] - held[0];
    assert!(grew <= 256, "{grew} more bytes held at 8 h 1 min than at 1 h: {held:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
