//! The overlay's cost per scene: how many shapes it paints and how many vertices they make. At
//! today's settings they're pinned to the counts of the commit before the options (`TODAY`); at
//! every look and size they stay within a fifth more; and in a release build a pass of each of the
//! three busiest takes under 2 ms.

use crate::scenes::ICONS;
use augur_core::builds::{PathRow, RowItem};
use augur_core::combo::{ChainCount, Combo, Progress, Track};
use augur_core::geometry::{Layout, Rect, card_frames};
use augur_core::icons::Icons;
use augur_core::overlay::{Card, Grade, Item, Look, Overlay, PickBlock, PickWhy};
use augur_ui::fonts::{self, UiFaces};
use augur_ui::overlay::{ItemIcons, paint};
use augur_ui::place::{Scale, pick_fits};
use egui::epaint::Primitive;
use egui::{Context, Pos2, RawInput, Shape, ViewportId};

/// Each scene's counts at today's settings, as `print_counts` printed them on the commit before the
/// options: (scene, shapes, vertices).
const TODAY: &[(&str, usize, usize)] = &[
    ("cards-1080", 111, 5730),
    ("cards-1440", 111, 5730),
    ("four-1440", 144, 6728),
    ("cards-1080-150", 111, 5730),
    ("tracker-dead", 111, 7528),
    ("tracker-paths", 116, 6520),
    ("bench-1080", 100, 2000),
    ("pick-1080", 178, 9453),
];

fn client(w: i32, h: i32) -> Rect {
    Rect { x: 0, y: 0, w, h }
}

/// A pick screen `w` × `h` in `layout`: an A with a note, a few-games card with a ✦ note, a C and,
/// on a fourth card, a B with a haste note; the two lines above.
fn cards(w: i32, h: i32, layout: Layout) -> Overlay {
    let frames = card_frames(client(w, h), layout);
    let marks = [
        (Grade::Letter('A'), Some(52.6), Some("Builds Archmage loop (2 of 3)")),
        (Grade::FewGames, None, Some("✦ Upgrades your Sword of Blossoming Dawn")),
        (Grade::Letter('C'), Some(48.3), None),
        (Grade::Letter('B'), Some(50.1), Some("+60 haste → 145 / 220")),
    ];
    let cards = frames
        .iter()
        .zip(marks)
        .map(|(f, (grade, win_rate, note))| Card {
            frame: *f,
            grade,
            win_rate,
            note: note.map(String::from),
            destiny: vec![],
        })
        .collect();
    let last = frames[frames.len() - 1];
    Overlay {
        client: client(w, h),
        cards,
        row: Some(Rect { w: last.x + last.w - frames[0].x, ..frames[0] }),
        under: vec![
            "Archmage loop: alternate Q and E so every refund lands on the loop.".into(),
            "haste 85 / 220 · E 4.9 s, Q 5.4 s".into(),
        ],
        ..Overlay::default()
    }
}

/// A pick at 1080p with its block beside the cards (the scene's `cards`, their two lines gone): the
/// compact tracker with its count (no tip, as at a pick), the plan, the progress row's maxed target
/// and cooldowns, and a why, at the spot `pick_fits` gives it.
fn pick() -> Overlay {
    let cards = cards(1920, 1080, Layout::Three);
    let at = pick_fits(cards.client, Layout::Three, &Look::default(), Scale::new(1080, 1.0))
        .expect("a block fits beside three cards at 1920 x 1080");
    let combo =
        Combo { expanded: false, destiny: false, tip: None, ..tracker(false).combo.expect("a tracker") };
    let block = PickBlock {
        at,
        combo: Some(combo),
        count: Some(ChainCount { picked: 2, full: 3 }),
        plan: Some("Alternate Q and E so every refund lands on the loop.".into()),
        maxed: Some("(510 maxed)".into()),
        cooldowns: vec!["Q 5.4 s".into(), "W 7.6 s".into()],
        fresh: true,
        why: Some(PickWhy { named: None, text: "Your Q and E carry the loop, and this finishes it.".into() }),
    };
    Overlay { under: vec![], pick: Some(block), ..cards }
}

/// The tracker while dead at 1080p: expanded, ✦, a goal, the rank to hold, a two-line tip, the
/// Weapon of Destiny's label and four items; with `paths`, two path rows in their place.
fn tracker(paths: bool) -> Overlay {
    let item = |id, name: &str| Item { id, name: name.into() };
    let row = |ids: [i64; 4], lift| PathRow {
        items: ids.iter().enumerate().map(|(k, id)| RowItem { item: item(*id, ""), owned: k == 0 }).collect(),
        lift: Some(lift),
        popular: false,
    };
    let combo = Combo {
        title: "Archmage loop".into(),
        star: true,
        track: Some(Track::Stat {
            label: "haste".into(),
            now: "85".into(),
            target: "255".into(),
            progress: Progress::Far,
        }),
        condition: Some("Keep E at rank 1".into()),
        tip: Some("Alternate Q and E, and keep the others ready so every refund lands on the loop".into()),
        items: vec![
            item(2517, "Endless Hunger"),
            item(3118, "Malignance"),
            item(4005, "Imperial Mandate"),
            item(4628, "Horizon Focus"),
        ],
        rows: if paths {
            vec![row([4629, 3118, 4005, 4628], 34), row([3032, 3085, 3031, 2523], -14)]
        } else {
            vec![]
        },
        expanded: true,
        destiny: true,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    Overlay { client: client(1920, 1080), combo: Some(combo), ..Overlay::default() }
}

/// Champion select at 1080p: a win rate under each of the bench's ten portraits.
fn bench() -> Overlay {
    let client = client(1920, 1080);
    let bench = augur_core::bench::slots(client)
        .into_iter()
        .enumerate()
        .map(|(k, slot)| augur_core::bench::Label { slot, rate: 47.0 + k as f32 })
        .collect();
    Overlay { client, bench, ..Overlay::default() }
}

/// The scenes, and the pixels per point each is painted at.
fn scenes() -> Vec<(&'static str, Overlay, f32)> {
    vec![
        ("cards-1080", cards(1920, 1080, Layout::Three), 1.0),
        ("cards-1440", cards(2560, 1440, Layout::Three), 1.0),
        ("four-1440", cards(2560, 1440, Layout::Four), 1.0),
        ("cards-1080-150", cards(1920, 1080, Layout::Three), 1.5),
        ("tracker-dead", tracker(false), 1.0),
        ("tracker-paths", tracker(true), 1.0),
        ("bench-1080", bench(), 1.0),
        ("pick-1080", pick(), 1.0),
    ]
}

/// A context with Augur's fonts (egui's own in place of Segoe UI).
fn context() -> Context {
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces::default());
    ctx
}

/// One pass's input over `overlay`'s client at `ppp`.
fn input(overlay: &Overlay, ppp: f32) -> RawInput {
    let size = egui::vec2(overlay.client.w as f32, overlay.client.h as f32) / ppp;
    let mut input =
        RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
    input
}

/// How many shapes `shape` is: a `Vec` by its members.
fn shapes_in(shape: &Shape) -> usize {
    match shape {
        Shape::Vec(shapes) => shapes.iter().map(shapes_in).sum(),
        _ => 1,
    }
}

/// One pass painting `overlay` at `ppp` on `ctx`, tessellated: its shapes and its vertices.
fn paint_once(ctx: &Context, overlay: &Overlay, ppp: f32, icons: &mut ItemIcons) -> (usize, usize) {
    let mut out = ctx.run_ui(input(overlay, ppp), |ui| paint(ui.painter(), overlay, icons));
    out.textures_delta.clear();
    let shapes = out.shapes.iter().map(|c| shapes_in(&c.shape)).sum();
    let vertices = ctx
        .tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point)
        .iter()
        .map(|p| match &p.primitive {
            Primitive::Mesh(m) => m.vertices.len(),
            _ => 0,
        })
        .sum();
    (shapes, vertices)
}

/// `overlay`'s counts at `ppp` on a context of its own, after a pass that loads its icons.
fn count(overlay: &Overlay, ppp: f32) -> (usize, usize) {
    let ctx = context();
    let mut icons = ItemIcons::new(Icons::decode(ICONS).expect("the built-in icons are valid"));
    paint_once(&ctx, overlay, ppp, &mut icons);
    paint_once(&ctx, overlay, ppp, &mut icons)
}

#[test]
#[ignore = "prints the counts for TODAY: cargo test -p augur-preview counts::print_counts -- --ignored --nocapture"]
fn print_counts() {
    for (name, overlay, ppp) in scenes() {
        let (shapes, vertices) = count(&overlay, ppp);
        println!("    (\"{name}\", {shapes}, {vertices}),");
    }
}

#[test]
fn at_today_s_settings_each_scene_paints_today_s_shapes_and_vertices() {
    let scenes = scenes();
    assert_eq!(scenes.len(), TODAY.len(), "a count for each scene");
    for ((name, overlay, ppp), (today, shapes, vertices)) in scenes.iter().zip(TODAY) {
        assert_eq!(name, today);
        assert_eq!(count(overlay, *ppp), (*shapes, *vertices), "{name}");
    }
}

mod sized {
    //! The same scenes at every look and size: the cards at each look and card-notes size, the
    //! tracker at each of its sizes, at the spot `look_for` gives it on its screen; a pick block at
    //! both, placed again for each look (`with_pick_for_look`).
    use super::*;
    use augur_core::settings::{CARD_SIZES, CardLook, Choice, STEP, TRACKER_SIZES};
    use augur_ui::place;
    use std::time::{Duration, Instant};

    /// `overlay` as the game loop sets it for its look: the pick block placed again at the size
    /// and spot the look gives the tracker, or, where `pick_fits` says it doesn't fit, the two
    /// lines above the cards in its place.
    fn with_pick_for_look(mut overlay: Overlay) -> Overlay {
        let layout = if overlay.cards.len() == 4 { Layout::Four } else { Layout::Three };
        let Some(block) = overlay.pick.as_mut() else { return overlay };
        let (w, h) = (overlay.client.w, overlay.client.h);
        match pick_fits(overlay.client, layout, &overlay.look, Scale::new(h, 1.0)) {
            Some(at) => block.at = at,
            None => {
                overlay.pick = None;
                overlay.under = cards(w, h, layout).under;
            }
        }
        overlay
    }

    /// Every scene at every look and size it has, named.
    fn every() -> Vec<(String, &'static str, Overlay, f32)> {
        let mut out = Vec::new();
        for (name, overlay, ppp) in scenes() {
            // The pick block's rows grow with the tracker, so its scene is held at the tracker's
            // sizes as well as the cards' looks.
            if overlay.pick.is_some() || overlay.combo.is_some() {
                for size in (TRACKER_SIZES.0..=TRACKER_SIZES.1).step_by(STEP as usize) {
                    let choice = Choice { tracker_size: size, ..Choice::default() };
                    let look = place::look_for(overlay.client.w, overlay.client.h, &choice);
                    let at_look = Overlay { look, ..overlay.clone() };
                    out.push((format!("{name} at {size}%"), name, with_pick_for_look(at_look), ppp));
                }
            }
            if overlay.combo.is_none() {
                for card_look in CardLook::ALL {
                    for size in (CARD_SIZES.0..=CARD_SIZES.1).step_by(STEP as usize) {
                        let look = Look { cards: size, card_look, ..Look::default() };
                        let named = format!("{name} in {} at {size}%", card_look.name());
                        out.push((named, name, Overlay { look, ..overlay.clone() }, ppp));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn at_every_look_and_size_each_scene_paints_at_most_a_fifth_more() {
        for (named, name, overlay, ppp) in every() {
            let &(_, shapes, vertices) =
                TODAY.iter().find(|t| t.0 == name).unwrap_or_else(|| panic!("no count today for {name}"));
            let (s, v) = count(&overlay, ppp);
            assert!(
                s * 5 <= shapes * 6 && v * 5 <= vertices * 6,
                "{named}: {s} shapes and {v} vertices, against today's {shapes} and {vertices}"
            );
        }
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "a timing, for a release build: cargo test -p augur-preview --release counts::"
    )]
    fn the_busiest_scene_paints_in_under_2_ms() {
        // Only the three that make the most vertices: the slowest of every scene's median would be
        // the noisiest, not the busiest.
        let mut busiest: Vec<(usize, String, Overlay, f32)> = every()
            .into_iter()
            .map(|(named, _, overlay, ppp)| (count(&overlay, ppp).1, named, overlay, ppp))
            .collect();
        busiest.sort_by_key(|b| std::cmp::Reverse(b.0));
        let mut worst = (String::new(), Duration::ZERO);
        for (_, named, overlay, ppp) in busiest.into_iter().take(3) {
            let ctx = context();
            let mut icons = ItemIcons::new(Icons::decode(ICONS).expect("the built-in icons are valid"));
            for _ in 0..20 {
                paint_once(&ctx, &overlay, ppp, &mut icons);
            }
            let mut times: Vec<Duration> = (0..50)
                .map(|_| {
                    let t = Instant::now();
                    paint_once(&ctx, &overlay, ppp, &mut icons);
                    t.elapsed()
                })
                .collect();
            times.sort();
            if times[25] > worst.1 {
                worst = (named, times[25]);
            }
        }
        println!("the slowest of the busiest three: {} in {:?}", worst.0, worst.1);
        assert!(worst.1 < Duration::from_millis(2), "{} takes {:?}", worst.0, worst.1);
    }
}
