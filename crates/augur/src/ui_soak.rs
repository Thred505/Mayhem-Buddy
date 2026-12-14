//! The UI thread's heap over many games, with the built-in data: what the overlay window and the
//! spells panel hold at each game's end doesn't grow, and neither does the font atlas. Paints as a
//! game does: the spells panel in champion select, card screens with their rerolls, and the dead
//! panel expanded. egui's own faces and the bundled Caveat only, so it runs the same anywhere.

use augur_core::geometry::Rect as GameRect;
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::notes::Scene;
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::riot::Build;
use augur_core::styles::StylePack;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::overlay::ItemIcons;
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

/// One frame as the app runs it: run, tessellate, and drop the texture deltas (a painter would
/// upload them).
fn frame(ctx: &Context, paint: impl FnMut(&mut egui::Ui)) {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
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

/// `games` games, each screen drawn for `FRAMES` frames; and the number of item icons in the file.
fn soak(games: usize) -> (Vec<End>, usize) {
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
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // Made up front: its own growth would count.
    let mut ends = Vec::with_capacity(games);
    frame(&ctx, |_| {});
    for _ in 0..games {
        let champion = rng.pick(&champions);
        if let Some(spells) = LobbySpells::new(&pack, &styles, champion) {
            for _ in 0..FRAMES {
                frame(&ctx, |ui| {
                    augur_ui::lobby::paint(ui, &spells, augur_ui::lobby::Layout::Panel, &[], &mut icons);
                });
            }
        }
        let mut picks: Vec<i64> = Vec::new();
        for screen in 0..5 {
            // A card screen and two rerolls, at more haste each screen.
            for _ in 0..3 {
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
                    frame(&ctx, |ui| augur_ui::overlay::paint(ui.painter(), &shown, &mut icons));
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
                frame(&ctx, |ui| augur_ui::overlay::paint(ui.painter(), &shown, &mut icons));
            }
        }
        // The game's end: nothing to show, for two frames: egui lets go of text laid out for the
        // last one shown only when a frame doesn't use it.
        frame(&ctx, |_| {});
        frame(&ctx, |_| {});
        let atlas = ctx.fonts(|f| f.font_image_resolution());
        let textures = ctx.tex_manager().read().num_allocated();
        ends.push(End { held: crate::heap::live(), atlas, textures });
    }
    (ends, in_file)
}

/// The bytes held at the 12th game's end may be at most this many more than at the 3rd's: the first
/// games make what's made once. Measured +34 KB (a debug build, 1.6 s): the item icons drawn for the
/// first time (22 to 50 textures) and the glyphs of new text. A leak of 16 KiB a game is 144 KiB
/// over those nine games, and this fails at 181 KB with one. A data release changes the games
/// painted, so the bound has room.
const BOUND: isize = 128 << 10;

#[test]
fn the_ui_s_heap_and_font_atlas_stay_flat_over_twelve_games() {
    let (ends, in_file) = soak(12);
    let grew = ends[11].held - ends[2].held;
    assert!(grew <= BOUND, "{grew} more bytes held after game 12 than after game 3: {ends:?}");
    assert!(ends[2..].iter().all(|e| e.atlas == ends[2].atlas), "the font atlas grew: {ends:?}");
    // One texture for the atlas, one for each icon drawn: never one a frame.
    assert!(ends[11].textures <= 1 + in_file, "{} textures, {in_file} icons: {ends:?}", ends[11].textures);
}
