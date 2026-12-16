//! The UI thread's heap over many games, with the built-in data: what the overlay window and the
//! spells panel hold at each game's end doesn't grow, and neither does the font atlas. Paints as a
//! game does: the spells panel in champion select, card screens with their rerolls (and each
//! screen's pick block on a 1024x576 window and its four-card lines), and the dead panel
//! expanded. egui's own faces and the bundled Caveat only, so it runs the same anywhere.

use augur_core::geometry::{Layout, Rect as GameRect};
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::notes::{Scene, Why};
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::riot::Build;
use augur_core::styles::StylePack;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::overlay::ItemIcons;
use augur_ui::place::{Scale, pick_fits};
use egui::{Context, Pos2, RawInput, Rect, ViewportId, vec2};
use std::collections::BTreeMap;

/// The GPU's largest texture side that egui's font atlas takes its width from (capped there).
const MAX_SIDE: usize = 16384;

/// A small fixed-seed generator, so every run paints the same games.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[(self.next() % from.len() as u64) as usize]
    }
}

/// The window the games are painted on, and the small one the pick block's pass uses (the lobby's).
const FULL: (f32, f32) = (1920.0, 1080.0);
const SMALL: (f32, f32) = (1024.0, 576.0);

/// A style's why, long enough to run to four rows in the pick block and to cut in a line above the
/// cards.
const WHY: &str = "Recursion and Shrink Engine both cut every cooldown, so the loop spells come back before \
                   the fight ends, and every refund lands on the loop.";

/// One frame as the app runs it, on a window `size` big: run, tessellate, and drop the texture
/// deltas (a painter would upload them).
fn frame(ctx: &Context, size: (f32, f32), paint: impl FnMut(&mut egui::Ui)) {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1))),
        max_texture_side: Some(MAX_SIDE),
        ..Default::default()
    };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
    let mut out = ctx.run_ui(input, paint);
    std::hint::black_box(ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point));
    out.textures_delta.clear();
}

/// What one game's end leaves: the bytes this thread holds, the font atlas and the textures.
#[derive(Clone, Copy, Debug)]
struct End {
    held: isize,
    atlas: [usize; 2],
    textures: usize,
}

/// `games` games, each screen drawn for `FRAMES` frames, then the same games again: each pass's
/// ends, and the number of item icons in the file. The second pass draws nothing for the first time.
fn soak(games: usize) -> ([Vec<End>; 2], usize) {
    const FRAMES: usize = 2;
    let pack = DataPack::from_json(crate::STARTER).expect("the built-in pack");
    let styles = StylePack::from_json(crate::STYLES).expect("the built-in styles").0;
    let reasons = Reasons::from_json(crate::REASONS).expect("the built-in reasons");
    let file = Icons::decode(crate::ICONS).expect("the built-in icons");
    let in_file = file.png.len();
    let items: Vec<i64> = file.png.keys().copied().collect();
    let champions: Vec<i64> = pack.champions.iter().map(|c| c.id).collect();
    let augments: Vec<i64> = pack.augments.iter().map(|a| a.id).collect();
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces { regular: None, semibold: None, semibold_italic: None });
    let mut icons = ItemIcons::new(file);
    let client = GameRect { x: 0, y: 0, w: 1920, h: 1080 };
    // Made up front: their own growth would count.
    let mut passes = [Vec::with_capacity(games), Vec::with_capacity(games)];
    frame(&ctx, FULL, |_| {});
    for ends in &mut passes {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..games {
            let champion = rng.pick(&champions);
            if let Some(spells) = LobbySpells::new(&pack, &styles, champion) {
                for _ in 0..FRAMES {
                    frame(&ctx, FULL, |ui| {
                        augur_ui::lobby::paint(ui, &spells, augur_ui::lobby::Layout::Panel, &[], &mut icons);
                    });
                }
            }
            let mut picks: Vec<i64> = Vec::new();
            for screen in 0..5 {
                // A card screen and two rerolls, at more haste each screen.
                for reroll in 0..3 {
                    let slots: Vec<Option<i64>> = (0..3).map(|_| Some(rng.pick(&augments))).collect();
                    let build = Build {
                        stats: BTreeMap::from([("abilityHaste".to_string(), 40.0 + screen as f64 * 20.0)]),
                        ranks: [3, 2, 1, 1],
                        dead: false,
                        items: (0..screen).map(|_| rng.pick(&items)).collect(),
                    };
                    let scene = Scene {
                        pack: &pack,
                        styles: &styles,
                        champion: Some(champion),
                        picks: &picks,
                        build: Some(&build),
                        reasons: &reasons,
                    };
                    let shown = Overlay::new(&scene, Some(&slots), client, false);
                    for _ in 0..FRAMES {
                        frame(&ctx, FULL, |ui| augur_ui::overlay::paint(ui.painter(), &shown, &mut icons));
                    }
                    if reroll == 0 {
                        // The pick block on a 1024x576 window, with a why under the plan; and a
                        // Maestro screen's four cards, where it can't fit: the lines above them, the
                        // why as the second.
                        let small = GameRect { x: 0, y: 0, w: SMALL.0 as i32, h: SMALL.1 as i32 };
                        let mut block = Overlay::new(&scene, Some(&slots), small, false);
                        let at = pick_fits(small, Layout::Three, &block.look, Scale::new(small.h, 1.0))
                            .expect("the block fits a 1024x576 window");
                        let why = Why { id: "soak".into(), name: "Big Archmage".into(), why: WHY.into() };
                        block.under.clear();
                        block.pick = Some(scene.pick_block(at, Some(&why), true));
                        for _ in 0..FRAMES {
                            frame(&ctx, SMALL, |ui| {
                                augur_ui::overlay::paint(ui.painter(), &block, &mut icons)
                            });
                        }
                        let four: Vec<Option<i64>> = slots.iter().copied().chain([slots[1]]).collect();
                        let mut maestro = Overlay::new(&scene, Some(&four), client, false);
                        maestro.under.truncate(1);
                        maestro.under.push(WHY.into());
                        for _ in 0..FRAMES {
                            frame(&ctx, FULL, |ui| {
                                augur_ui::overlay::paint(ui.painter(), &maestro, &mut icons)
                            });
                        }
                    }
                }
                picks.push(rng.pick(&augments));
                // Dead, with the panel expanded.
                let build = Build {
                    stats: BTreeMap::from([("abilityHaste".to_string(), 85.0)]),
                    ranks: [3, 2, 1, 1],
                    dead: true,
                    items: (0..=screen).map(|_| rng.pick(&items)).collect(),
                };
                let scene = Scene {
                    pack: &pack,
                    styles: &styles,
                    champion: Some(champion),
                    picks: &picks,
                    build: Some(&build),
                    reasons: &reasons,
                };
                let shown = Overlay::new(&scene, None, client, true);
                for _ in 0..FRAMES {
                    frame(&ctx, FULL, |ui| augur_ui::overlay::paint(ui.painter(), &shown, &mut icons));
                }
            }
            // The game's end: nothing to show, for two frames: egui lets go of text laid out for the
            // last one shown only when a frame doesn't use it.
            frame(&ctx, FULL, |_| {});
            frame(&ctx, FULL, |_| {});
            let atlas = ctx.fonts(|f| f.font_image_resolution());
            let textures = ctx.tex_manager().read().num_allocated();
            ends.push(End { held: crate::heap::live(), atlas, textures });
        }
    }
    (passes, in_file)
}

/// The first pass, from the 3rd game's end to the 12th's: what each game draws for the first time
/// may hold at most this many more bytes, so a cache of what was shown that never lets go fails it.
/// Measured +51 KB: the item icons drawn for the first time (22 to 50 textures) and the glyphs of
/// new text, with the pick block on a small window and the lines over four cards. A leak of 16 KiB
/// a game is 144 KiB over those nine games. A data release changes the games painted, so the bound
/// has room.
const NEW_BOUND: isize = 128 << 10;

/// The second pass, the same games drawn again: the bytes held at any of its ends may be at most
/// this many more than at the first pass's end, by when every icon, glyph and text was made once.
/// Measured 0 B (a debug build, 5 s for both passes), the same at every end. A leak of 512 B a
/// game is 6 KiB over the twelve games.
const AGAIN_BOUND: isize = 4 << 10;

#[test]
fn the_ui_s_heap_and_font_atlas_stay_flat_over_twelve_games() {
    let ([first, again], in_file) = soak(12);
    let made = first[11];
    let grew = made.held - first[2].held;
    assert!(grew <= NEW_BOUND, "{grew} more bytes held after game 12 than after game 3: {first:?}");
    let grew = again.iter().map(|e| e.held - made.held).max().unwrap();
    assert!(grew <= AGAIN_BOUND, "{grew} more bytes held in the same games drawn again: {first:?} {again:?}");
    // The first games make the atlas; it then keeps its size.
    let atlas = first[2].atlas;
    assert!(
        first[2..].iter().chain(&again).all(|e| e.atlas == atlas),
        "the font atlas grew: {first:?} {again:?}"
    );
    // One texture for the atlas, one for each icon drawn: never one a frame, and none made again.
    assert!(made.textures <= 1 + in_file, "{} textures, {in_file} icons: {first:?}", made.textures);
    assert!(again.iter().all(|e| e.textures == made.textures), "textures made again: {again:?}");
}
