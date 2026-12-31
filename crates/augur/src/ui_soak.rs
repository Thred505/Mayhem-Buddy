//! The UI thread's heap over many games, with the built-in data: what the overlay window and the
//! spells panel hold at each game's end doesn't grow, and neither does the font atlas. Paints as a
//! game does: the spells panel in champion select, card screens with their rerolls (and each
//! screen's pick block on a 1024x576 window and its four-card lines), and the dead panel
//! expanded. egui's own faces and the bundled Caveat only, so it runs the same anywhere.
//!
//! Then the same with the app's windows as windows of their own (`Viewports`): the overlay, the
//! spells window in champion select, and the Options window with its box, opened and closed every
//! game; every card size, look and tracker size; and three resolutions at three scales.

use augur_core::bench::{self, Label};
use augur_core::game::Status;
use augur_core::geometry::{Layout, Rect as GameRect};
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::notes::{Scene, Why};
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::riot::Build;
use augur_core::settings::{CARD_SIZES, CardLook, Choice, STEP, TRACKER_SIZES};
use augur_core::styles::StylePack;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::options::{FIRST_SIZE, Life, Options, box_shows, options_id};
use augur_ui::overlay::ItemIcons;
use augur_ui::place::{Scale, look_for, pick_fits};
use augur_ui::place_live::{Placer, box_rect};
use augur_ui::shell::{overlay_id, overlay_viewport, place_id, place_viewport, spells_id, spells_viewport};
use augur_ui::status::View;
use augur_ui::theme::{BG, MAIN_WIDTH};
use egui::epaint::ClippedShape;
use egui::{
    Context, Event, Key, Modifiers, OrderedViewportIdMap, PointerButton, Pos2, RawInput, Rect, Shape,
    ViewportId, ViewportIdMap, ViewportOutput, pos2, vec2,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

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

/// The app's windows as eframe 0.38 runs them on one `Context`, for the app's own window code is
/// Windows-only. Each window's pass is its own `run_ui`, with its own size, scale and input. Each
/// rule follows eframe 0.38's native (glow) path, at these lines of its source:
/// - Deferred windows are windows of their own: `set_embed_viewports(false)`, as
///   `native/winit_integration.rs:69` does on a desktop. A bare `Context` would draw each as an
///   `egui::Window` inside the main one (egui `context.rs:4652-4656`).
/// - A window's input: its `viewport_id`, `screen_rect`, scale and events (egui-winit
///   `lib.rs:335-348`), and `viewports` with the windows' infos (`native/glow_integration.rs:706-710`).
///   egui reads the running window's info as its pass begins (`RawInput::viewport`,
///   `raw_input.rs:116`).
/// - A deferred window's pass runs the callback the main pass gave it
///   (`native/epi_integration.rs:350-354`, called by `run_ui_and_paint` at
///   `glow_integration.rs:819-821`).
/// - Which windows there are comes from the main pass's `viewport_output`: one in it is made or
///   kept, one left out is closed (`handle_viewport_output` and `remove_viewports_not_in`,
///   `glow_integration.rs:1552-1623`, run after each pass at 847 and 981). egui drops a child the
///   main pass left out (`context.rs:3281-3315`), and with it the child's input, areas,
///   interactions and popups (`Memory::begin_pass`, `memory/mod.rs:808-816`); not its keyboard
///   focus (826-829) or the entries it put in egui's per-Id store, which `Left::data` counts.
/// - Order: eframe runs a window's pass when that window redraws (`native/run.rs:439-443`), each
///   window on its own repaint time, a hidden one painted directly (`run.rs:210-256`); a window
///   neither shown nor holding a shown one gets no pass at all (`glow_integration.rs:699-701`,
///   715-716), and one whose redraw is overdue gets its logic only (`run.rs:271-288`). Here each
///   main pass is followed by one pass of each window it kept, in the output's order: at least
///   as many passes as eframe gives each window, so growth per pass shows sooner, never later.
///
/// Not mirrored, and harmless here: the infos of all five windows are listed, closed ones too,
/// where eframe lists the windows it has (egui reads only the running window's, and prunes by
/// its own list, `context.rs:741-743`); `RawInput::time` is left to egui, so each window keeps its
/// own clock where eframe gives all one; every window has the focus; and the windows are pruned
/// from the main pass's output only, where eframe prunes after every pass (a child's own pass
/// prunes only its own children, `context.rs:3298-3311`, so the lists are the same).
struct Viewports {
    ctx: Context,
    /// Each window's inner size in points and its pixels per point: all five windows, set up front
    /// and never pruned, for egui needs a window's info from its first pass.
    sizes: ViewportIdMap<(egui::Vec2, f32)>,
    /// Input for a window's next pass.
    events: ViewportIdMap<Vec<Event>>,
    /// Each open window's last pass: its shapes, to find a label in.
    shapes: ViewportIdMap<Vec<ClippedShape>>,
    /// The windows open after the last main pass, the main one first.
    open: Vec<ViewportId>,
}

impl Viewports {
    /// The five windows on a 1080p monitor at 100 %, none of them open yet.
    fn new() -> Viewports {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        fonts::install(&ctx, UiFaces { regular: None, semibold: None, semibold_italic: None });
        let mut w = Viewports {
            ctx,
            sizes: ViewportIdMap::default(),
            events: ViewportIdMap::default(),
            shapes: ViewportIdMap::default(),
            open: Vec::new(),
        };
        w.on(HD);
        w
    }

    /// The windows on `m`: the overlay over all of it, the others at their sizes in points; each
    /// at its scale.
    fn on(&mut self, m: Monitor) {
        self.size(ViewportId::ROOT, vec2(MAIN_WIDTH, 250.0), m.ppp);
        self.size(overlay_id(), m.points(m.w, m.h), m.ppp);
        self.size(spells_id(), vec2(300.0, 560.0), m.ppp);
        self.size(options_id(), FIRST_SIZE, m.ppp);
        self.size(place_id(), vec2(240.0, 160.0), m.ppp);
    }

    /// `id`'s size in points and its scale, from its next pass on.
    fn size(&mut self, id: ViewportId, points: egui::Vec2, ppp: f32) {
        self.sizes.insert(id, (points, ppp));
    }

    /// One main pass, `keep` keeping the windows, then one pass of each window it kept.
    fn pass(&mut self, keep: &mut dyn FnMut(&mut egui::Ui)) {
        let out = self.run(ViewportId::ROOT, |ui| keep(ui));
        // egui's output lists the windows still open (a BTreeMap, so in a fixed order).
        let kept: Vec<(ViewportId, Arc<egui::DeferredViewportUiCallback>)> = out
            .into_iter()
            .filter(|(id, _)| *id != ViewportId::ROOT)
            .filter_map(|(id, o)| o.viewport_ui_cb.map(|cb| (id, cb)))
            .collect();
        self.open = std::iter::once(ViewportId::ROOT).chain(kept.iter().map(|(id, _)| *id)).collect();
        // A closed window's last shapes and unsent input go with it, so what the harness holds is
        // the same whenever the same windows are open.
        let open = &self.open;
        self.shapes.retain(|id, _| open.contains(id));
        self.events.retain(|id, _| open.contains(id));
        for (id, cb) in kept {
            self.run(id, |ui| cb(ui));
        }
    }

    /// `n` main passes.
    fn passes(&mut self, n: usize, keep: &mut dyn FnMut(&mut egui::Ui)) {
        for _ in 0..n {
            self.pass(keep);
        }
    }

    /// One `run_ui` of window `id`: its input, then its shapes kept and tessellated, its texture
    /// deltas dropped (a painter would upload them). The output's windows.
    fn run(&mut self, id: ViewportId, ui: impl FnMut(&mut egui::Ui)) -> OrderedViewportIdMap<ViewportOutput> {
        let (points, _) = self.sizes[&id];
        let mut input = RawInput {
            viewport_id: id,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, points)),
            max_texture_side: Some(MAX_SIDE),
            events: self.events.remove(&id).unwrap_or_default(),
            ..Default::default()
        };
        for (&v, &(_, ppp)) in &self.sizes {
            input.viewports.entry(v).or_default().native_pixels_per_point = Some(ppp);
        }
        let mut out = self.ctx.run_ui(input, ui);
        std::hint::black_box(self.ctx.tessellate(out.shapes.clone(), out.pixels_per_point));
        self.shapes.insert(id, std::mem::take(&mut out.shapes));
        out.textures_delta.clear();
        out.viewport_output
    }

    /// `events` for window `id`'s next pass, then a main pass.
    fn send(&mut self, id: ViewportId, events: Vec<Event>, keep: &mut dyn FnMut(&mut egui::Ui)) {
        self.events.insert(id, events);
        self.pass(keep);
    }

    /// A click on `at` in window `id`: the pointer there, a press and a release, each with a main
    /// pass. egui hits a press against the widgets of the pass before it.
    fn click(&mut self, id: ViewportId, at: Pos2, keep: &mut dyn FnMut(&mut egui::Ui)) {
        self.send(id, vec![Event::PointerMoved(at)], keep);
        self.send(id, vec![button(at, true)], keep);
        self.send(id, vec![button(at, false)], keep);
    }

    /// Where window `id`'s last pass drew the text `label`: the centre of its first copy that
    /// shows (inside its clip).
    fn label(&self, id: ViewportId, label: &str) -> Option<Pos2> {
        fn find(shape: &Shape, clip: Rect, label: &str) -> Option<Pos2> {
            match shape {
                Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, clip, label)),
                Shape::Text(t) if t.galley.text() == label => {
                    let r = t.galley.rect.translate(t.pos.to_vec2());
                    clip.intersects(r).then(|| r.center())
                }
                _ => None,
            }
        }
        self.shapes.get(&id)?.iter().find_map(|c| find(&c.shape, c.clip_rect, label))
    }

    fn is_open(&self, id: ViewportId) -> bool {
        self.open.contains(&id)
    }

    /// What a game's end leaves.
    fn end(&self) -> Left {
        Left {
            held: crate::heap::live(),
            atlas: self.ctx.fonts(|f| f.font_image_resolution()),
            textures: self.ctx.tex_manager().read().num_allocated(),
            data: self.ctx.memory(|m| m.data.len()),
            open: Open {
                overlay: self.is_open(overlay_id()),
                spells: self.is_open(spells_id()),
                options: self.is_open(options_id()),
                place: self.is_open(place_id()),
            },
        }
    }
}

/// The primary button pressed or released at `at`.
fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

/// A monitor: its size in pixels and its pixels per point.
#[derive(Clone, Copy, Debug)]
struct Monitor {
    w: i32,
    h: i32,
    ppp: f32,
}

impl Monitor {
    /// `w` × `h` pixels in points.
    fn points(self, w: i32, h: i32) -> egui::Vec2 {
        vec2(w as f32 / self.ppp, h as f32 / self.ppp)
    }
}

/// 1080p at 100 %.
const HD: Monitor = Monitor { w: 1920, h: 1080, ppp: 1.0 };

/// What a game's end leaves in the app's windows: `End`'s three, the entries in egui's per-Id
/// store (where widgets keep state across passes), and which windows are open.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Left {
    held: isize,
    atlas: [usize; 2],
    textures: usize,
    data: usize,
    open: Open,
}

/// The windows open besides the main one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Open {
    overlay: bool,
    spells: bool,
    options: bool,
    place: bool,
}

/// In the lobby after a game: the overlay's window only, with nothing on it.
const OVERLAY_ONLY: Open = Open { overlay: true, spells: false, options: false, place: false };

/// In the lobby after a game with spells on: the spells window kept too, hidden.
const OVERLAY_AND_SPELLS: Open = Open { spells: true, ..OVERLAY_ONLY };

/// The windows open at each game's end, as the app keeps them: the overlay's, and the spells
/// window's from the first game with spells on (`spelled`).
fn open_at_ends(spelled: &[bool]) -> Vec<Open> {
    let mut kept = false;
    spelled
        .iter()
        .map(|&s| {
            kept |= s;
            if kept { OVERLAY_AND_SPELLS } else { OVERLAY_ONLY }
        })
        .collect()
}

/// What the windows draw, shared with their passes as the app's `Shared` is. The test never holds
/// its lock across a pass: the passes take it.
struct Lobby {
    overlay: Overlay,
    spells: Option<LobbySpells>,
    /// The spells window's viewport is kept (the app's `spells_kept`).
    spells_kept: bool,
    options: Option<Options>,
    placer: Placer,
    /// The cursor in screen pixels, as `win::cursor()` gives it to the box's window.
    cursor: Option<(i32, i32)>,
    /// The monitor the box is placed on.
    frame: GameRect,
    view: View,
    /// The player's options, as the app's `Shared::choice`: what Options opens on, and what its
    /// changes and Save send.
    choice: Choice,
    /// The gear was clicked: the next main pass opens Options.
    gear: bool,
    /// Options is open (the app's `Shared::options_open`), and its window's life across openings.
    open: bool,
    life: Life,
}

impl Lobby {
    /// Nothing up, in the lobby (so Place on screen is on), on the 1080p monitor.
    fn new() -> Lobby {
        Lobby {
            overlay: Overlay::default(),
            spells: None,
            spells_kept: false,
            options: None,
            placer: Placer::default(),
            cursor: None,
            frame: GameRect { x: 0, y: 0, w: HD.w, h: HD.h },
            view: View {
                status: Status::InLobby,
                champion: None,
                data: "Patch 16.24 · 255 play styles".into(),
                logs_on: true,
                cleared: 0,
                reading_off: false,
                old_launcher: false,
            },
            choice: Choice::default(),
            gear: false,
            open: false,
            life: Life::new(None),
        }
    }
}

/// The main window's pass as the app's opens and keeps the others (`open_options`, `keep_overlay`,
/// `keep_options`): a gear click opens Options; the overlay always; the spells window from the first
/// champion select with spells on, kept between them (its window is always found here, and paints
/// nothing without spells); the Options window while it's open, and its box while it places the tracker before
/// a game. A window left out closes; Options' content and the box's pointer go with theirs. Each
/// window's pass as the app's: the overlay's paint; Options' content and its `Life` (`options_pass`,
/// with no work area to keep it in, as when Windows doesn't say, and without `watch`, which gives
/// up an opening not drawn in 5 s); the box's `Placer` while it shows (`place_window`). The spells
/// window paints the panel only: the app's also sizes itself, marks its rows and draws its strips
/// (`spells_window`).
fn keeper(lobby: Arc<Mutex<Lobby>>, icons: Arc<Mutex<ItemIcons>>) -> impl FnMut(&mut egui::Ui) {
    move |ui| {
        let ctx = ui.ctx().clone();
        let (l, i) = (lobby.clone(), icons.clone());
        ctx.show_viewport_deferred(overlay_id(), overlay_viewport(), move |ui, _| {
            let shown = l.lock().unwrap().overlay.clone();
            augur_ui::overlay::paint(ui.painter(), &shown, &mut i.lock().unwrap());
        });
        let (spells, open, builder, shows) = {
            let mut l = lobby.lock().unwrap();
            let l = &mut *l;
            // The gear: a closed window opens, its content made from the options now.
            if std::mem::take(&mut l.gear) && l.life.gear(&ctx, &mut l.open, Instant::now()) {
                l.options = Some(Options::new(l.choice, &l.view));
            }
            if !l.open {
                l.options = None;
            }
            let shows = l.open && box_shows(l.options.as_ref().is_some_and(Options::placing), l.view.status);
            if !shows {
                l.placer = Placer::default();
            }
            l.spells_kept = augur_ui::shell::spells_kept(l.spells.is_some(), true, l.spells_kept);
            (l.spells_kept, l.open, l.life.builder(), shows)
        };
        if spells {
            let (l, i) = (lobby.clone(), icons.clone());
            ctx.show_viewport_deferred(spells_id(), spells_viewport(), move |ui, _| {
                if let Some(s) = &l.lock().unwrap().spells {
                    augur_ui::lobby::paint(
                        ui,
                        s,
                        augur_ui::lobby::Layout::Panel,
                        &[],
                        &mut i.lock().unwrap(),
                    );
                }
            });
        }
        if open {
            let l = lobby.clone();
            ctx.show_viewport_deferred(options_id(), builder, move |ui, _| {
                ui.painter().rect_filled(ui.ctx().viewport_rect().expand(2.0), 0.0, BG);
                let mut l = l.lock().unwrap();
                let Lobby { options, view, choice, open, life, .. } = &mut *l;
                life.began(ui.ctx());
                let Some(o) = options.as_mut() else { return };
                let pass = o.pass(ui, view, false, Instant::now());
                let asked = life.resize(ui.ctx(), &pass.commands);
                life.settle(ui.ctx(), asked, || None);
                life.closing(ui.ctx(), open);
                if let Some(c) = pass.changed {
                    *choice = c;
                }
            });
        }
        if shows {
            let l = lobby.clone();
            ctx.show_viewport_deferred(place_id(), place_viewport(), move |ui, _| {
                let mut l = l.lock().unwrap();
                let Lobby { options, placer, cursor, frame, view, .. } = &mut *l;
                let Some(o) = options.as_mut().filter(|o| box_shows(o.placing(), view.status)) else {
                    return;
                };
                let choice = o.choice();
                if let Some(at) = placer.pass(ui, *frame, &choice, *cursor) {
                    o.place_on_screen(at);
                }
            });
        }
    }
}

/// The built-in data the windows' soaks paint with.
struct Data {
    pack: DataPack,
    styles: StylePack,
    reasons: Reasons,
    champions: Vec<i64>,
    augments: Vec<i64>,
    items: Vec<i64>,
    /// The item icons in the file.
    in_file: usize,
}

impl Data {
    /// The data, and the item icons for the windows.
    fn new() -> (Data, ItemIcons) {
        let pack = DataPack::from_json(crate::STARTER).expect("the built-in pack");
        let styles = StylePack::from_json(crate::STYLES).expect("the built-in styles").0;
        let reasons = Reasons::from_json(crate::REASONS).expect("the built-in reasons");
        let file = Icons::decode(crate::ICONS).expect("the built-in icons");
        let champions = pack.champions.iter().map(|c| c.id).collect();
        let augments = pack.augments.iter().map(|a| a.id).collect();
        let (items, in_file) = (file.png.keys().copied().collect(), file.png.len());
        (Data { pack, styles, reasons, champions, augments, items, in_file }, ItemIcons::new(file))
    }
}

/// The windows' soaks' seed, as today's soak's.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// An Options window's options other than today's.
const TRIED: Choice =
    Choice { tracker_size: 120, tracker_at: None, card_size: 80, card_look: CardLook::Clean };

/// One game on monitor `m`, with each screen shown for two main passes: champion select (the
/// spells window, and the bench's win rates on the overlay), then the spells window hidden at the
/// champion select's end, and kept; the
/// game's card screens with their rerolls, each screen's pick block on a 1024x576 overlay and its
/// four-card lines, and the dead panel; the game's end, nothing on the overlay. Then the lobby's
/// Options round (`options_round`): game `g` even opens today's options and saves, odd opens
/// `TRIED` and cancels. Whether the champion had spells to show.
fn a_game(
    w: &mut Viewports,
    keep: &mut dyn FnMut(&mut egui::Ui),
    lobby: &Mutex<Lobby>,
    d: &Data,
    rng: &mut Rng,
    m: Monitor,
    g: usize,
) -> bool {
    const FRAMES: usize = 2;
    let client = GameRect { x: 0, y: 0, w: m.w, h: m.h };
    w.on(m);
    let champion = rng.pick(&d.champions);
    let (spelled, kept_before) = {
        let mut l = lobby.lock().unwrap();
        let kept_before = l.spells_kept;
        l.frame = client;
        l.spells = LobbySpells::new(&d.pack, &d.styles, champion);
        let bench = bench::slots(client)
            .into_iter()
            .map(|slot| Label { slot, rate: 45.0 + (rng.next() % 100) as f32 / 10.0 });
        l.overlay = Overlay { client, bench: bench.collect(), ..Overlay::default() };
        (l.spells.is_some(), kept_before)
    };
    w.passes(FRAMES, keep);
    assert_eq!(
        w.is_open(spells_id()),
        spelled || kept_before,
        "the spells window is open while there are spells, and kept after"
    );
    {
        let mut l = lobby.lock().unwrap();
        (l.spells, l.overlay) = (None, Overlay::default());
    }
    w.passes(FRAMES, keep);
    let show = |w: &mut Viewports, keep: &mut dyn FnMut(&mut egui::Ui), shown: Overlay| {
        lobby.lock().unwrap().overlay = shown;
        w.passes(FRAMES, keep);
    };
    let mut picks: Vec<i64> = Vec::new();
    for screen in 0..5 {
        // A card screen and two rerolls, at more haste each screen.
        for reroll in 0..3 {
            let slots: Vec<Option<i64>> = (0..3).map(|_| Some(rng.pick(&d.augments))).collect();
            let build = Build {
                stats: BTreeMap::from([("abilityHaste".to_string(), 40.0 + screen as f64 * 20.0)]),
                ranks: [3, 2, 1, 1],
                dead: false,
                items: (0..screen).map(|_| rng.pick(&d.items)).collect(),
            };
            let scene = Scene {
                pack: &d.pack,
                styles: &d.styles,
                champion: Some(champion),
                picks: &picks,
                build: Some(&build),
                reasons: &d.reasons,
            };
            show(w, keep, Overlay::new(&scene, Some(&slots), client, false));
            if reroll == 0 {
                // The pick block on a 1024x576 overlay, with a why under the plan; and four cards,
                // where it can't fit: the lines above them, the why as the second.
                let small = GameRect { x: 0, y: 0, w: SMALL.0 as i32, h: SMALL.1 as i32 };
                let mut block = Overlay::new(&scene, Some(&slots), small, false);
                let at = pick_fits(small, Layout::Three, &block.look, Scale::new(small.h, 1.0))
                    .expect("the block fits a 1024x576 window");
                let why = Why { id: "soak".into(), name: "Big Archmage".into(), why: WHY.into() };
                block.under.clear();
                block.pick = Some(scene.pick_block(at, Some(&why), true));
                w.size(overlay_id(), m.points(small.w, small.h), m.ppp);
                show(w, keep, block);
                w.size(overlay_id(), m.points(m.w, m.h), m.ppp);
                let four: Vec<Option<i64>> = slots.iter().copied().chain([slots[1]]).collect();
                let mut maestro = Overlay::new(&scene, Some(&four), client, false);
                maestro.under.truncate(1);
                maestro.under.push(WHY.into());
                show(w, keep, maestro);
            }
        }
        picks.push(rng.pick(&d.augments));
        // Dead, with the panel expanded.
        let build = Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), 85.0)]),
            ranks: [3, 2, 1, 1],
            dead: true,
            items: (0..=screen).map(|_| rng.pick(&d.items)).collect(),
        };
        let scene = Scene {
            pack: &d.pack,
            styles: &d.styles,
            champion: Some(champion),
            picks: &picks,
            build: Some(&build),
            reasons: &d.reasons,
        };
        show(w, keep, Overlay::new(&scene, None, client, true));
    }
    // The game's end: nothing to show.
    show(w, keep, Overlay::default());
    let save = g.is_multiple_of(2);
    options_round(w, keep, lobby, if save { Choice::default() } else { TRIED }, save);
    spelled
}

/// The lobby's Options round: the window opens with `choice`; Place on screen; the box dragged
/// right by the cursor; then Save (`save`) or Cancel, and the box's window closes; then the Options
/// window closes.
fn options_round(
    w: &mut Viewports,
    keep: &mut dyn FnMut(&mut egui::Ui),
    lobby: &Mutex<Lobby>,
    choice: Choice,
    save: bool,
) {
    let draft =
        |lobby: &Mutex<Lobby>| lobby.lock().unwrap().options.as_ref().map(|o| (o.choice(), o.placing()));
    open_options(lobby, choice);
    w.passes(2, keep);
    let place = w.label(options_id(), "Place on screen").expect("Options draws Place on screen");
    w.click(options_id(), place, keep);
    assert_eq!(draft(lobby), Some((choice, true)), "Place on screen began placing");
    // The box's window opens on the main pass after the release.
    w.pass(keep);
    assert!(w.is_open(place_id()), "the box's window opened");
    // The box taken at its middle, and dragged right 40 pixels a pass.
    let frame = lobby.lock().unwrap().frame;
    let b = box_rect(frame, &choice).expect("a box on the monitor");
    let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
    let p = pos2(20.0, 40.0);
    lobby.lock().unwrap().cursor = Some((x, y));
    w.send(place_id(), vec![Event::PointerMoved(p), button(p, true)], keep);
    for k in 1..=4 {
        lobby.lock().unwrap().cursor = Some((x + 40 * k, y));
        w.send(place_id(), vec![Event::PointerMoved(p + vec2(40.0 * k as f32, 0.0))], keep);
    }
    w.send(place_id(), vec![button(p + vec2(160.0, 0.0), false)], keep);
    lobby.lock().unwrap().cursor = None;
    let (moved, _) = draft(lobby).expect("Options is open");
    assert_ne!(moved.tracker_at, choice.tracker_at, "the box's drag moved the tracker");
    let end = if save { "Save" } else { "Cancel" };
    let at = w.label(options_id(), end).unwrap_or_else(|| panic!("Options draws {end}"));
    w.click(options_id(), at, keep);
    let (kept, placing) = draft(lobby).expect("Options is open");
    assert!(!placing && kept == if save { moved } else { choice }, "{end} ended placing: {kept:?}");
    w.passes(2, keep);
    assert!(!w.is_open(place_id()), "the box's window closed");
    close_options(w, keep, lobby);
}

/// The player's options set to `choice`, and the gear clicked: the next main pass opens Options.
fn open_options(lobby: &Mutex<Lobby>, choice: Choice) {
    let mut l = lobby.lock().unwrap();
    (l.choice, l.gear) = (choice, true);
}

/// Esc in the Options window, then two main passes: it closes.
fn close_options(w: &mut Viewports, keep: &mut dyn FnMut(&mut egui::Ui), lobby: &Mutex<Lobby>) {
    w.send(options_id(), vec![key(Key::Escape)], keep);
    assert!(!lobby.lock().unwrap().open, "Esc closed Options");
    w.passes(2, keep);
}

/// Each game's end holds the same as the last game's of the first pass: the windows opened and
/// closed (Options and its box) or kept hidden (the spells window), and Options' Save and Cancel,
/// add nothing. It would catch a window that stays open, egui keeping state per opening, and Options or the box
/// keeping content past their close. Measured: 4 entries in egui's store at every end, the atlas
/// 16384 x 64, 54 textures; the second pass's ends from 2.3 KB under to 0.7 KB over the first's
/// last, with no trend (a debug build, about 2 s). The swing is the card
/// notes' and the pick block's wraps, 64 of each kept in egui's store and cleared whole at the
/// next (`overlay.rs`, `combo.rs`): a data release changes what fills them, so `AGAIN_BOUND`'s
/// room over it can shrink.
#[test]
fn the_windows_hold_nothing_new_over_twelve_games_of_opening_and_closing_them() {
    let (d, icons) = Data::new();
    let lobby = Arc::new(Mutex::new(Lobby::new()));
    let mut keep = keeper(lobby.clone(), Arc::new(Mutex::new(icons)));
    let mut w = Viewports::new();
    // Made up front: their own growth would count.
    let (mut passes, mut spelled) =
        ([Vec::with_capacity(12), Vec::with_capacity(12)], Vec::with_capacity(24));
    w.pass(&mut keep);
    for ends in &mut passes {
        let mut rng = Rng(SEED);
        for g in 0..12 {
            spelled.push(a_game(&mut w, &mut keep, &lobby, &d, &mut rng, HD, g));
            ends.push(w.end());
        }
    }
    assert!(spelled.contains(&true), "no champion had spells: the spells window never opened");
    let [first, again] = passes;
    for (g, (end, want)) in first.iter().chain(&again).zip(open_at_ends(&spelled)).enumerate() {
        assert_eq!(end.open, want, "game {}: the windows open at its end: {first:?} {again:?}", g + 1);
    }
    let made = first[11];
    let grew = again.iter().map(|e| e.held - made.held).max().unwrap();
    assert!(grew <= AGAIN_BOUND, "{grew} more bytes held in the same games again: {first:?} {again:?}");
    assert!(again.iter().all(|e| e.data == made.data), "egui's per-Id store grew: {first:?} {again:?}");
    assert!(
        again.iter().all(|e| e.atlas == made.atlas && e.textures == made.textures),
        "the font atlas grew or textures were made again: {first:?} {again:?}"
    );
    assert!(made.textures <= 1 + d.in_file, "{} textures, {} icons: {first:?}", made.textures, d.in_file);
}

/// Every choice soak B draws: each card size in each look (24), then each tracker size (15).
fn every_choice() -> Vec<Choice> {
    let ((c0, c1), (t0, t1)) = (CARD_SIZES, TRACKER_SIZES);
    let cards = (c0..=c1).step_by(STEP as usize).flat_map(|card_size| {
        CardLook::ALL.into_iter().map(move |card_look| Choice { card_size, card_look, ..Choice::default() })
    });
    let trackers =
        (t0..=t1).step_by(STEP as usize).map(|tracker_size| Choice { tracker_size, ..Choice::default() });
    cards.chain(trackers).collect()
}

/// A card screen, and the dead panel of the same game with its tracker: the first champion in
/// `rng`'s order whose tracker shows while dead.
fn screens(d: &Data, rng: &mut Rng) -> (Overlay, Overlay) {
    let client = GameRect { x: 0, y: 0, w: HD.w, h: HD.h };
    for _ in 0..100 {
        let champion = rng.pick(&d.champions);
        let picks: Vec<i64> = (0..2).map(|_| rng.pick(&d.augments)).collect();
        let slots: Vec<Option<i64>> = (0..3).map(|_| Some(rng.pick(&d.augments))).collect();
        let build = Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), 85.0)]),
            ranks: [3, 2, 1, 1],
            dead: true,
            items: (0..3).map(|_| rng.pick(&d.items)).collect(),
        };
        let scene = Scene {
            pack: &d.pack,
            styles: &d.styles,
            champion: Some(champion),
            picks: &picks,
            build: Some(&build),
            reasons: &d.reasons,
        };
        let dead = Overlay::new(&scene, None, client, true);
        if dead.combo.is_some() {
            return (Overlay::new(&scene, Some(&slots), client, false), dead);
        }
    }
    panic!("no champion in a hundred shows a tracker while dead");
}

/// A key pressed.
fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// One opening of Options at today's options, its two sliders moved end to end by the keyboard as a
/// player drags them: the tracker's 100 → 75 → 145 → 100, then the card notes' 100 → 65 → 100. At
/// each step the overlay's `cards` are drawn at the step's options, as the app draws them.
fn slide(w: &mut Viewports, keep: &mut dyn FnMut(&mut egui::Ui), lobby: &Mutex<Lobby>, cards: &Overlay) {
    open_options(lobby, Choice::default());
    w.passes(2, keep);
    let mut press = |w: &mut Viewports, k: Key, times: usize| {
        for _ in 0..times {
            w.send(options_id(), vec![key(k)], keep);
            let mut l = lobby.lock().unwrap();
            let choice = l.options.as_ref().expect("Options is open").choice();
            l.overlay = Overlay { look: look_for(HD.w, HD.h, &choice), ..cards.clone() };
            drop(l);
            w.pass(keep);
        }
        lobby.lock().unwrap().options.as_ref().expect("Options is open").choice()
    };
    // Tab: the screen, Place on screen, then the tracker's slider.
    press(w, Key::Tab, 3);
    let (low, high) = (press(w, Key::ArrowLeft, 5), press(w, Key::ArrowRight, 14));
    let back = press(w, Key::ArrowLeft, 9);
    assert_eq!([low, high, back].map(|c| c.tracker_size), [75, 145, 100], "the tracker's slider");
    // Tab: its Reset, the looks, then the card notes' slider.
    press(w, Key::Tab, 3);
    let (low, back) = (press(w, Key::ArrowLeft, 7), press(w, Key::ArrowRight, 7));
    assert_eq!([low, back].map(|c| c.card_size), [65, 100], "the card notes' slider");
    // Esc closes it and takes the focus away, so the next opening's first Tab is on the screen
    // again: egui keeps a window's focus across its closing.
    lobby.lock().unwrap().overlay = Overlay::default();
    close_options(w, keep, lobby);
}

/// The font atlas after every card size, look and tracker size at 1080p: one sweep may grow it to
/// this height at most (it's `MAX_SIDE` wide, today's GPUs' largest side), and the sweep again not
/// at all. Measured 64: the bound leaves one doubling of room.
const SWEPT_ATLAS_HEIGHT: usize = 128;

/// Each of the 39 choices opens Options on it, and draws a card screen and the dead panel (its
/// tracker) at its look; then one opening's sliders are moved end to end. The atlas grows once to
/// at most `SWEPT_ATLAS`, and the same sweep again makes no glyph, texture or egui state anew and
/// holds nothing more. It would catch text laid out or glyphs made again for a size already drawn,
/// and the atlas doubling past its bound. Measured: the atlas 16384 x 64 throughout; the second
/// sweep holds 0 B more at every reading (a debug build, about 1 s).
#[test]
fn every_card_size_look_and_tracker_size_grows_the_font_atlas_once() {
    let (d, icons) = Data::new();
    let lobby = Arc::new(Mutex::new(Lobby::new()));
    let mut keep = keeper(lobby.clone(), Arc::new(Mutex::new(icons)));
    let mut w = Viewports::new();
    let (cards, dead) = screens(&d, &mut Rng(SEED));
    let choices = every_choice();
    assert_eq!(choices.len(), 39);
    // Made up front: their own growth would count.
    let mut sweeps = [Vec::with_capacity(choices.len() + 1), Vec::with_capacity(choices.len() + 1)];
    w.pass(&mut keep);
    for ends in &mut sweeps {
        for &choice in &choices {
            let look = look_for(HD.w, HD.h, &choice);
            open_options(&lobby, choice);
            w.passes(2, &mut keep);
            for shown in [&cards, &dead] {
                lobby.lock().unwrap().overlay = Overlay { look, ..shown.clone() };
                w.passes(2, &mut keep);
            }
            lobby.lock().unwrap().overlay = Overlay::default();
            close_options(&mut w, &mut keep, &lobby);
            ends.push(w.end());
        }
        slide(&mut w, &mut keep, &lobby, &cards);
        ends.push(w.end());
    }
    let [first, again] = sweeps;
    assert!(
        first.iter().chain(&again).all(|e| e.open == OVERLAY_ONLY),
        "a window stayed open after a choice: {first:?} {again:?}"
    );
    let made = *first.last().unwrap();
    assert!(made.atlas[1] <= SWEPT_ATLAS_HEIGHT, "the font atlas after every size and look: {first:?}");
    assert!(made.textures <= 1 + d.in_file, "{} textures, {} icons: {first:?}", made.textures, d.in_file);
    let grew = again.iter().map(|e| e.held - made.held).max().unwrap();
    assert!(grew <= AGAIN_BOUND, "{grew} more bytes held in the same sweep again: {first:?} {again:?}");
    assert!(again.iter().all(|e| e.data == made.data), "egui's per-Id store grew: {first:?} {again:?}");
    assert!(
        again.iter().all(|e| e.atlas == made.atlas && e.textures == made.textures),
        "the font atlas grew or textures were made again: {first:?} {again:?}"
    );
}

/// Every resolution at every scale, each once: 1080p, 1440p and 768p at 100 %, 125 % and 150 %.
const MONITORS: [Monitor; 9] = [
    Monitor { w: 1920, h: 1080, ppp: 1.0 },
    Monitor { w: 2560, h: 1440, ppp: 1.25 },
    Monitor { w: 1366, h: 768, ppp: 1.5 },
    Monitor { w: 1920, h: 1080, ppp: 1.5 },
    Monitor { w: 2560, h: 1440, ppp: 1.0 },
    Monitor { w: 1366, h: 768, ppp: 1.25 },
    Monitor { w: 1920, h: 1080, ppp: 1.25 },
    Monitor { w: 2560, h: 1440, ppp: 1.5 },
    Monitor { w: 1366, h: 768, ppp: 1.0 },
];

/// Soak A's game once on each of `monitors`, every window at the monitor's scale, `rounds` times:
/// each round's ends, whether each game had spells on (every round's in turn), and the item icons
/// in the file.
fn games_on(monitors: &[Monitor], rounds: usize) -> (Vec<Vec<Left>>, Vec<bool>, usize) {
    let (d, icons) = Data::new();
    let lobby = Arc::new(Mutex::new(Lobby::new()));
    let mut keep = keeper(lobby.clone(), Arc::new(Mutex::new(icons)));
    let mut w = Viewports::new();
    // Made up front: their own growth would count.
    let mut ends: Vec<Vec<Left>> = (0..rounds).map(|_| Vec::with_capacity(monitors.len())).collect();
    let mut spelled = Vec::with_capacity(rounds * monitors.len());
    w.pass(&mut keep);
    for round in &mut ends {
        let mut rng = Rng(SEED);
        for (k, &m) in monitors.iter().enumerate() {
            spelled.push(a_game(&mut w, &mut keep, &lobby, &d, &mut rng, m, k));
            round.push(w.end());
        }
    }
    (ends, spelled, d.in_file)
}

/// Soak A's game once on each of the nine monitors, every window at the monitor's scale, then the
/// nine again: the second round makes no glyph, texture or egui state anew and holds nothing more,
/// and the textures are those the same games make on one monitor at 100 %. It would catch glyphs,
/// text or icon textures made again per size or scale, and a window's state kept per scale.
/// Measured: the atlas grows to 16384 x 256 at 125 % and 150 %; the second round's ends within
/// 1.8 KB of the first's last, over six rounds a cycle of three, not a climb: the card notes' and
/// wraps' caches clearing at their cap, as in soak A (a debug build, about 3 s with the run at
/// 100 %).
#[test]
fn three_resolutions_at_three_scales_hold_nothing_new_the_second_time() {
    let (rounds, spelled, in_file) = games_on(&MONITORS, 2);
    let [first, again] = [&rounds[0], &rounds[1]];
    for (g, (end, want)) in first.iter().chain(again).zip(open_at_ends(&spelled)).enumerate() {
        assert_eq!(end.open, want, "game {}: the windows open at its end: {first:?} {again:?}", g + 1);
    }
    let made = *first.last().unwrap();
    assert!(made.textures <= 1 + in_file, "{} textures, {in_file} icons: {first:?}", made.textures);
    let grew = again.iter().map(|e| e.held - made.held).max().unwrap();
    assert!(grew <= AGAIN_BOUND, "{grew} more bytes held in the same games again: {first:?} {again:?}");
    assert!(again.iter().all(|e| e.data == made.data), "egui's per-Id store grew: {first:?} {again:?}");
    assert!(
        again.iter().all(|e| e.atlas == made.atlas && e.textures == made.textures),
        "the font atlas grew or textures were made again: {first:?} {again:?}"
    );
    // Measured after the rounds, so its own memory isn't in theirs.
    let once = games_on(&[HD; MONITORS.len()], 1).0[0].last().unwrap().textures;
    assert_eq!(made.textures, once, "textures made per scale: {first:?}");
}
