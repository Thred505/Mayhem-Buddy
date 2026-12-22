//! Soak test: 2,000 paint passes of the overlay and the spells window keep memory, textures and galleys flat.
//!
//! The counting allocator below counts the whole process, so this file holds exactly one `#[test]`.

use augur_core::bench::{self, Label};
use augur_core::builds::{PathRow, RowItem};
use augur_core::combo::{ChainCount, Combo, Lead, Progress, Track};
use augur_core::geometry::{Layout, Rect, card_frames};
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::overlay::{Card, Grade, Item, Look, Overlay, PickBlock, PickWhy};
use augur_core::pack::DataPack;
use augur_core::styles::StylePack;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::overlay::{ItemIcons, paint};
use augur_ui::place::{Scale, pick_fits};
use egui::{Context, Pos2, RawInput, UiBuilder, ViewportId, pos2, vec2};
use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

/// Passes per scene, and the pass after which everything must have settled.
const PASSES: usize = 2000;
const WARM_UP: usize = 100;
/// Room for allocator noise; the measured heap change is 0.
const HEAP_SLACK: usize = 64 * 1024;

/// The system allocator plus a count of the bytes that are live right now.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY (whole impl): every call is forwarded unchanged to `System`, which upholds the `GlobalAlloc` contract.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: AllocLayout) -> *mut u8 {
        // SAFETY: the caller's layout is passed straight to the system allocator.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            LIVE.fetch_add(layout.size(), Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: AllocLayout) {
        // SAFETY: `ptr` and `layout` come from the caller, who got them from this allocator.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: AllocLayout, new_size: usize) -> *mut u8 {
        // SAFETY: `ptr`, `layout` and `new_size` come from the caller, who got `ptr` from this allocator.
        let moved = unsafe { System.realloc(ptr, layout, new_size) };
        if !moved.is_null() {
            if new_size >= layout.size() {
                LIVE.fetch_add(new_size - layout.size(), Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Relaxed);
            }
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const CLIENT: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

/// Three cards and the two card lines. `rate` and `last_note` are the parts a scene can vary.
fn cards_scene(rate: f32, last_note: &str) -> Overlay {
    let f = card_frames(CLIENT, Layout::Three);
    let card = |i: usize, grade, win_rate, note: &str| Card {
        frame: f[i],
        grade,
        win_rate,
        note: Some(note.into()),
        destiny: vec![],
    };
    Overlay {
        client: CLIENT,
        cards: vec![
            card(0, Grade::Letter('S'), Some(rate), "Strong with Goliath"),
            card(1, Grade::FewGames, None, "Feeds Draw Your Sword: on-hit"),
            card(2, Grade::Letter('D'), Some(46.1), last_note),
        ],
        row: Some(Rect { x: f[0].x, w: f[2].x + f[2].w - f[0].x, ..f[0] }),
        under: vec!["Archmage loop: alternate Q and E".into(), "+60 haste → 145 / 220 (255 maxed)".into()],
        combo: None,
        bench: Vec::new(),
        look: Look::default(),
        pick: None,
    }
}

/// The Archmage loop's play line, and a why for it.
const PLAY: &str = "Alternate your two loop spells; keep the others ready so every refund lands on the loop.";
const WHY: &str = "Recursion and Shrink Engine both cut every cooldown, so the loop spells come back before \
                   the fight ends.";

/// Three cards and, beside them, the pick block of a ✦ style five picks long, two in: its
/// louder title and five marks, the goal with its cooldowns, the hold, four icons, the plan and the
/// why, on one shade. Nothing above the cards.
fn pick_scene(item_ids: &[i64]) -> Overlay {
    let mut overlay = cards_scene(54.2, "Builds Big Archmage (3 of 5)");
    overlay.under = Vec::new();
    let at = pick_fits(CLIENT, Layout::Three, &Look::default(), Scale::new(CLIENT.h, 1.0))
        .expect("the block fits");
    let combo = tracker_scene(item_ids, 85, false).combo.map(|c| Combo {
        title: "Big Archmage".into(),
        star: true,
        ..c
    });
    overlay.pick = Some(PickBlock {
        at,
        combo,
        count: Some(ChainCount { picked: 2, full: 5 }),
        plan: Some(PLAY.into()),
        maxed: Some("(510 maxed)".into()),
        cooldowns: vec!["E 4.9 s".into(), "Q 5.4 s".into()],
        fresh: true,
        why: Some(PickWhy { named: None, text: WHY.into() }),
    });
    overlay
}

/// Four cards on a 16:9 screen, where the block can't fit beside them: today's two lines above the
/// cards, the plan and then the why.
fn four_cards_scene() -> Overlay {
    let f = card_frames(CLIENT, Layout::Four);
    let card = |i: usize| Card {
        frame: f[i],
        grade: Grade::Letter('B'),
        win_rate: Some(50.1),
        note: Some("Strong with Goliath".into()),
        destiny: vec![],
    };
    Overlay {
        client: CLIENT,
        cards: (0..4).map(card).collect(),
        row: Some(Rect { x: f[0].x, w: f[3].x + f[3].w - f[0].x, ..f[0] }),
        under: vec![format!("Archmage loop: {PLAY}"), WHY.into()],
        ..Overlay::default()
    }
}

/// The bench's win rates under all ten portraits of a League client `client` big, from `rate`.
fn bench_scene(client: Rect, rate: impl Fn(usize) -> f32) -> Overlay {
    let slots = bench::slots(client);
    let bench = slots.into_iter().enumerate().map(|(k, slot)| Label { slot, rate: rate(k) }).collect();
    Overlay { client, bench, ..Overlay::default() }
}

/// The combo tracker: a goal at `haste` of 255, the rank to hold, and one icon (and, expanded, a
/// name) per item id.
fn tracker_scene(item_ids: &[i64], haste: u32, expanded: bool) -> Overlay {
    let items = item_ids.iter().map(|id| Item { id: *id, name: format!("Item number {id}") }).collect();
    Overlay {
        client: CLIENT,
        combo: Some(Combo {
            title: "Archmage loop".into(),
            star: false,
            track: Some(Track::Stat {
                label: "haste".into(),
                now: haste.to_string(),
                target: "255".into(),
                progress: Progress::of(haste.into(), 255.0),
            }),
            condition: Some("Keep Q at rank 1".into()),
            tip: None,
            items,
            rows: vec![],
            expanded,
            destiny: false,
            counts: vec![],
            leads: vec![],
            destiny_ids: vec![],
        }),
        ..Overlay::default()
    }
}

/// The tracker while dead with two path rows of `item_ids`, +3.4 and −1.4, the first row's first item
/// owned.
fn paths_scene(item_ids: &[i64]) -> Overlay {
    let mut overlay = tracker_scene(item_ids, 85, true);
    let row = |lift: i16| PathRow {
        items: (item_ids.iter().enumerate())
            .map(|(k, id)| RowItem { item: Item { id: *id, name: String::new() }, owned: k == 0 && lift > 0 })
            .collect(),
        lift: Some(lift),
        popular: false,
    };
    overlay.combo.as_mut().expect("the tracker").rows = vec![row(34), row(-14)];
    overlay
}

/// The soak's screen, in points: 1920 x 1080 at one pixel per point.
const SCREEN: egui::Vec2 = vec2(1920.0, 1080.0);

/// A `SCREEN` frame at one pixel per point.
fn frame_input() -> RawInput {
    let screen = egui::Rect::from_min_size(Pos2::ZERO, SCREEN);
    let mut input = RawInput { screen_rect: Some(screen), ..Default::default() };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
    input
}

/// What must stay flat: live heap bytes, textures, cached galleys and egui's memory map.
struct Sample {
    heap: usize,
    textures: usize,
    galleys: usize,
    memory: usize,
}

fn sample(ctx: &Context) -> Sample {
    Sample {
        heap: LIVE.load(Relaxed),
        textures: ctx.tex_manager().read().num_allocated(),
        galleys: ctx.fonts(|f| f.num_galleys_in_cache()),
        memory: ctx.memory(|m| m.data.len()),
    }
}

/// Runs `scene` for `PASSES` passes the way eframe does (run, drop texture uploads, tessellate), then
/// checks that nothing grew after the warm-up. Prints one line for the scene.
fn soak(name: &str, mut scene: impl FnMut(usize, &mut egui::Ui, &mut ItemIcons)) {
    let started = Instant::now();
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces::default());
    let mut icons = ItemIcons::new(Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap());
    let (mut settled, mut peak) = (None, 0);
    for pass in 1..=PASSES {
        let mut out = ctx.run_ui(frame_input(), |ui| scene(pass, ui, &mut icons));
        out.textures_delta.clear();
        drop(ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point));
        drop(out);
        if pass == WARM_UP {
            settled = Some(sample(&ctx));
        } else if pass > WARM_UP {
            peak = peak.max(LIVE.load(Relaxed));
        }
    }
    let (settled, end) = (settled.unwrap(), sample(&ctx));
    let ms = started.elapsed().as_secs_f64() * 1000.0 / PASSES as f64;
    println!(
        "{name}: heap {} -> {} B (peak {peak} B), textures {} -> {}, galleys {} -> {}, {ms:.2} ms per pass",
        settled.heap, end.heap, settled.textures, end.textures, settled.galleys, end.galleys,
    );
    assert_eq!(end.textures, settled.textures, "{name}: texture count rose");
    assert_eq!(end.memory, settled.memory, "{name}: egui memory entries rose");
    assert!(end.galleys <= settled.galleys, "{name}: galley cache rose");
    assert!(end.heap <= settled.heap + HEAP_SLACK, "{name}: live heap rose by more than {HEAP_SLACK} B");
    assert!(
        peak <= settled.heap + HEAP_SLACK,
        "{name}: heap peaked more than {HEAP_SLACK} B above pass {WARM_UP}"
    );
}

#[test]
fn two_thousand_passes_keep_textures_galleys_memory_and_heap_flat() {
    let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
    let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
    let spells = LobbySpells::new(&pack, &styles, 1).expect("Annie's spells");
    let item_ids: Vec<i64> = styles.items.keys().take(4).copied().collect();

    let cards = cards_scene(54.2, "Wants autos; you cast spells, and this note runs long enough to balance");
    soak("three cards + card lines", |_, ui, icons| paint(ui.painter(), &cards, icons));

    // Notes that end in a count and are cut, at Options' smallest card size: the lettered one tries
    // many heads before one fits; the few-games one goes through the same cut once its card lays
    // the note out as a lettered card's.
    let mut cut = cards_scene(54.2, "Builds Spellblade and every other style it starts on the way (2 of 3)");
    cut.cards[1].note = Some("Builds Ultimate Awakening chain (2 of 3)".into());
    cut.look.cards = 65;
    // The scene paints a count kept after a cut name (checked once); the soak then times it with
    // the notes kept in egui's memory.
    {
        fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| walk(s, texts)),
                egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                _ => {}
            }
        }
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut icons = ItemIcons::new(Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap());
        let mut texts = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(frame_input(), |ui| paint(ui.painter(), &cut, &mut icons));
            out.textures_delta.clear();
            texts.clear();
            out.shapes.iter().for_each(|c| walk(&c.shape, &mut texts));
        }
        assert!(texts.iter().any(|t| t.ends_with("… (2 of 3)")), "the count-keeping cut ran: {texts:?}");
    }
    soak("three cards at 65 %, counted notes cut", |_, ui, icons| paint(ui.painter(), &cut, icons));

    let pick = pick_scene(&item_ids);
    soak("three cards + the pick block, a ✦ style of five with a why", |_, ui, icons| {
        paint(ui.painter(), &pick, icons)
    });

    let mut chain = pick_scene(&item_ids);
    if let Some(b) = chain.pick.as_mut() {
        (b.plan, b.why, b.maxed, b.cooldowns) = (None, None, None, vec![]);
        b.count = Some(ChainCount { picked: 1, full: 5 });
        if let Some(c) = b.combo.as_mut() {
            c.track = Some(Track::Needs {
                picks: ["Magic Missile", "Goliath", "Tank Engine", "Giant Slayer"].map(String::from).to_vec(),
                progress: Progress::Far,
            });
        }
    }
    soak("three cards + the pick block, a chain with no play line wrapping its needs", |_, ui, icons| {
        paint(ui.painter(), &chain, icons)
    });

    let four = four_cards_scene();
    soak("four cards + card lines with a why", |_, ui, icons| paint(ui.painter(), &four, icons));

    let dead = tracker_scene(&item_ids, 85, true);
    soak("tracker while dead, 4 items", |_, ui, icons| paint(ui.painter(), &dead, icons));

    let paths = paths_scene(&item_ids);
    soak("tracker while dead, two path rows", |_, ui, icons| paint(ui.painter(), &paths, icons));

    let mut start = paths_scene(&item_ids);
    let combo = start.combo.as_mut().expect("the tracker");
    combo.title = "Start".into();
    combo.rows[1].popular = true;
    soak("Start, two rows, the second popular", |_, ui, icons| paint(ui.painter(), &start, icons));

    // Weapon of Destiny's Start: two items, each with its win rate and its part under it.
    let mut destiny = tracker_scene(&item_ids, 85, true);
    let combo = destiny.combo.as_mut().expect("the tracker");
    let lead =
        |k: usize, part| Lead { item: combo.items[k + 2].clone(), rate: Some(5290 - 150 * k as u16), part };
    let leads = vec![lead(0, 0), lead(1, 1)];
    (combo.title, combo.track, combo.condition, combo.tip) = ("Start".into(), None, None, None);
    (combo.items, combo.counts, combo.destiny, combo.leads) =
        (combo.items[..2].to_vec(), vec![1, 1], true, leads);
    soak("Start with Weapon of Destiny's two items", |_, ui, icons| paint(ui.painter(), &destiny, icons));

    // Alive, the haste goes up as you buy: a new number, and a new colour now and then.
    soak("compact tracker, haste changing every pass", |pass, ui, icons| {
        let overlay = tracker_scene(&item_ids, 60 + (pass % 211) as u32, false);
        paint(ui.painter(), &overlay, icons);
    });

    // A chain whose first pick fits after "needs " only without the "…" after it.
    let mut needs = tracker_scene(&item_ids, 85, false);
    if let Some(c) = needs.combo.as_mut() {
        (c.track, c.condition) = (
            Some(Track::Needs {
                picks: ["Empowered By The Faithful", "Goliath"].map(String::from).to_vec(),
                progress: Progress::Far,
            }),
            None,
        );
    }
    soak("compact tracker, a chain whose first pick fits only without its …", |_, ui, icons| {
        paint(ui.painter(), &needs, icons)
    });

    let panel = egui::Rect::from_min_size(pos2(1600.0, 100.0), augur_ui::lobby::panel_size(&spells));
    soak("lobby panel", |_, ui, icons| {
        ui.scope_builder(UiBuilder::new().max_rect(panel), |ui| {
            augur_ui::lobby::paint(ui, &spells, augur_ui::lobby::Layout::Panel, &[], icons);
        });
    });

    // The strip above the client, its rows going through every state.
    soak("spells strip, states changing every pass", |pass, ui, icons| {
        use augur_ui::lobby::{Layout, RowState::*};
        let states = [[Rest, Hover, Rest], [Rest, Pressed, Rest], [Rest, Set, Rest], [Failed, Rest, Rest]];
        let rect = egui::Rect::from_min_size(
            pos2(400.0, 20.0),
            augur_ui::lobby::size(ui.ctx(), &spells, Layout::Strip),
        );
        assert!(rect.right() <= SCREEN.x, "the strip ({rect:?}) fits the {} px screen", SCREEN.x);
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            augur_ui::lobby::paint(ui, &spells, Layout::Strip, &states[pass % states.len()], icons);
        });
    });

    let notes = [
        "Strong with Goliath",
        "Feeds Draw Your Sword: on-hit",
        "AP augment, you're AD",
        "Only empowers your R, Final Spark",
        "Snowballs off your takedowns",
    ];
    let bench = bench_scene(CLIENT, |k| 47.0 + k as f32);
    soak("bench labels, ten", |_, ui, icons| paint(ui.painter(), &bench, icons));

    // Swaps and rerolls: new numbers every pass, on a 1024x576 client at the type floor.
    let small = Rect { x: 0, y: 0, w: 1024, h: 576 };
    soak("bench labels at 1024x576, rates changing every pass", |pass, ui, icons| {
        let overlay = bench_scene(small, |k| 45.0 + ((pass + k) % 97) as f32 / 10.0);
        paint(ui.painter(), &overlay, icons);
    });

    soak("cards, text changing every pass", |pass, ui, icons| {
        let overlay = cards_scene(50.0 + (pass % 97) as f32 / 10.0, notes[pass % notes.len()]);
        paint(ui.painter(), &overlay, icons);
    });
}
