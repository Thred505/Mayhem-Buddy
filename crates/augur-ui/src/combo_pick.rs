//! Test only: the pick block's painter (`paint_pick`): one shade, the tracker on it with its louder
//! title and the chain's marks, the goal's cooldowns, the plan and the why, and the word cut they
//! share (`wrap`).

use super::*;
use crate::fonts::UiFaces;
use crate::place::{
    COMBO_TRACK, COMBO_WIDTH, NEEDS_ROWS, PIP, PIP_GAP, PIP_STEP, PIP_UP, PLAN_ROW, PLAN_ROWS, PLAN_TYPE,
    PickPlace, WHY_ROWS, pick_fits, pick_rows, pick_title, pip_scale,
};
use augur_core::combo::ChainCount;
use augur_core::geometry::{self, Layout, PickAt};
use augur_core::goals::LOOP_TIP;
use augur_core::overlay::{Item, Look, Overlay, PickBlock, PickWhy};
use augur_core::settings::Choice;
use egui::emath::Rot2;
use egui::epaint::{CircleShape, TextShape};
use egui::{Context, FontFamily, RawInput, ViewportId};
use std::collections::BTreeMap;

fn client(w: i32, h: i32) -> geometry::Rect {
    geometry::Rect { x: 0, y: 0, w, h }
}

/// The look the game loop resolves on a `w` × `h` client for a tracker at `size` percent.
fn look(w: i32, h: i32, size: u32) -> Look {
    place::look_for(w, h, &Choice { tracker_size: size, ..Choice::default() })
}

/// Where the block goes with three cards up, as the game loop decides it.
fn at(w: i32, h: i32, look: &Look) -> PickAt {
    pick_fits(client(w, h), Layout::Three, look, Scale::new(h, 1.0)).expect("the block fits")
}

fn item(id: i64) -> Item {
    Item { id, name: format!("item {id}") }
}

/// The Archmage loop at a pick (`Combo::at_pick`): a goal, the rank to hold, four items.
fn archmage() -> Combo {
    Combo {
        title: "Archmage loop".into(),
        star: false,
        track: Some(Track::Stat {
            label: "haste".into(),
            now: "85".into(),
            target: "220".into(),
            progress: Progress::Far,
        }),
        condition: Some("Keep E at rank 1".into()),
        tip: None,
        items: vec![item(4629), item(3118), item(4005), item(3032)],
        rows: vec![],
        expanded: false,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    }
}

/// A chain at a pick: its picks left and three items.
fn chain() -> Combo {
    Combo {
        title: "Bruiser chain".into(),
        track: Some(Track::Needs {
            picks: vec!["Goliath".into(), "Tank Engine".into()],
            progress: Progress::Far,
        }),
        condition: None,
        items: vec![item(3078), item(3085), item(3153)],
        ..archmage()
    }
}

/// A chain's picks left, more than any column holds.
const MANY: [&str; 6] =
    ["Magic Missile", "Goliath", "Tank Engine", "Giant Slayer", "Celestial Body", "Ice Cold"];

/// A chain at a pick with `MANY` picks left.
fn long_chain() -> Combo {
    let picks = MANY.iter().map(|p| p.to_string()).collect();
    Combo { track: Some(Track::Needs { picks, progress: Progress::Far }), ..chain() }
}

const PLAY: &str = "Alternate your two loop spells; keep the others ready so every refund lands on the loop.";
const WHY: &str = "Goliath, Tank Engine and Heartsteel make you huge, size stretches Tongue Lash, and \
                   Riftmaker turns health into AP.";

/// The block at `at` with the tracker `combo` at one pick of three, nothing under it.
fn block(at: PickAt, combo: Option<Combo>) -> PickBlock {
    let count = combo.as_ref().map(|_| ChainCount { picked: 1, full: 3 });
    PickBlock { at, combo, count, plan: None, maxed: None, cooldowns: vec![], fresh: true, why: None }
}

/// The overlay of a `w` × `h` client in `look` with `pick` up and nothing else.
fn on(w: i32, h: i32, look: Look, pick: PickBlock) -> Overlay {
    Overlay { client: client(w, h), look, pick: Some(pick), ..Overlay::default() }
}

/// A `side` × `side` PNG of one color.
fn png(side: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 120, 40, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn icons() -> ItemIcons {
    let ids = [4629, 3118, 4005, 3032, 3078, 3085, 3153];
    ItemIcons::new(augur_core::icons::Icons {
        version: 1,
        png: ids.iter().map(|id| (*id, png(48))).collect::<BTreeMap<_, _>>(),
    })
}

/// What `overlay::paint` adds for `o` at `ppp` pixels per point, the second frame's (the first lays
/// the fonts out).
fn painted(o: &Overlay, ppp: f32) -> Vec<Shape> {
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces::default());
    let size = vec2(o.client.w as f32, o.client.h as f32) / ppp;
    let mut input =
        RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
    let mut icons = icons();
    let mut shapes = Vec::new();
    for _ in 0..2 {
        let mut out = ctx.run_ui(input.clone(), |ui| crate::overlay::paint(ui.painter(), o, &mut icons));
        out.textures_delta.clear();
        shapes = out.shapes.into_iter().map(|c| c.shape).collect();
    }
    shapes
}

/// The block's scale on `o`'s client at `ppp`: the tracker's size, glanced.
fn scale(o: &Overlay, ppp: f32) -> Scale {
    Scale::new(o.client.h, ppp).sized(o.look.tracker).glanced()
}

/// Where `pick_rows` puts `o`'s block with the rows drawn in `shapes`.
fn placed(o: &Overlay, ppp: f32, shapes: &[Shape]) -> PickPlace {
    let b = o.pick.as_ref().expect("a block");
    let rows =
        |text: Option<&str>| text.and_then(|t| ink_starting(shapes, t)).map_or(0, |t| t.galley.rows.len());
    let plan = rows(b.plan.as_deref().map(first_word));
    let why = rows(b.why.as_ref().map(|w| first_word(w.named.as_deref().unwrap_or(&w.text))));
    let cooldowns = !b.cooldowns.is_empty() && ink_starting(shapes, &b.cooldowns[0]).is_some();
    let needs = inks(shapes)
        .into_iter()
        .find(|t| {
            let text = t.galley.text();
            text == "needs" || text.starts_with("needs ") || text.starts_with("needs\n")
        })
        .map_or(1, |t| t.galley.rows.len());
    pick_rows(b.at, b.combo.as_ref(), needs, plan, cooldowns, why, scale(o, ppp))
}

fn first_word(text: &str) -> &str {
    text.split_whitespace().next().unwrap_or_default()
}

fn texts(shapes: &[Shape]) -> Vec<&TextShape> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// Each outlined text once: its ink copy, the last of the copies that share its galley.
fn inks(shapes: &[Shape]) -> Vec<&TextShape> {
    let t = texts(shapes);
    t.iter()
        .enumerate()
        .filter(|(i, s)| t.get(i + 1).is_none_or(|n| !Arc::ptr_eq(&n.galley, &s.galley)))
        .map(|(_, s)| *s)
        .collect()
}

/// The outlined text that is `text`.
fn ink<'a>(shapes: &'a [Shape], text: &str) -> &'a TextShape {
    let all = inks(shapes);
    all.iter().copied().find(|t| t.galley.text() == text).unwrap_or_else(|| {
        panic!("no {text:?} in {:?}", all.iter().map(|t| t.galley.text()).collect::<Vec<_>>())
    })
}

/// The outlined text that starts with `start`.
fn ink_starting<'a>(shapes: &'a [Shape], start: &str) -> Option<&'a TextShape> {
    inks(shapes).into_iter().find(|t| t.galley.text().starts_with(start))
}

/// All copies of `t`'s text, in paint order: its drop, 8 outline copies, its ink.
fn copies<'a>(shapes: &'a [Shape], t: &TextShape) -> Vec<&'a TextShape> {
    texts(shapes).into_iter().filter(|s| Arc::ptr_eq(&s.galley, &t.galley)).collect()
}

/// Each section's text, colour, size and family.
fn sections(t: &TextShape) -> Vec<(String, Color32, f32, FontFamily)> {
    let job = &t.galley.job;
    job.sections
        .iter()
        .map(|s| {
            let range = usize::from(s.byte_range.start)..usize::from(s.byte_range.end);
            (
                job.text[range].to_string(),
                s.format.color,
                s.format.font_id.size,
                s.format.font_id.family.clone(),
            )
        })
        .collect()
}

fn circles(shapes: &[Shape]) -> Vec<&CircleShape> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Circle(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// The tracker's elliptical shades (`shade`).
fn shades(shapes: &[Shape]) -> Vec<&Mesh> {
    shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Mesh(m) if m.vertices.len() == 1 + 3 * SHADE_SEGMENTS => Some(&**m),
            _ => None,
        })
        .collect()
}

/// Where a turned text was set before its turn: its galley's top-left, unturned.
fn unturned(t: &TextShape) -> Pos2 {
    let a0 = Align2::LEFT_CENTER.pos_in_rect(&t.galley.rect).to_vec2();
    t.pos + Rot2::from_angle(t.angle) * a0 - a0
}

/// The pick title's end and its baseline there, lifted by the −2° turn: where the marks (or the
/// count's words) are set from.
fn title_end(t: &TextShape) -> (f32, f32) {
    let at = unturned(t);
    let w = t.galley.size().x;
    (at.x + w, at.y + crate::overlay::baseline(&t.galley) - w * 2f32.to_radians().sin())
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// The pick title: the first brush text.
fn title_ink(shapes: &[Shape]) -> &TextShape {
    let brush = fonts::brush(1.0).family;
    inks(shapes)
        .into_iter()
        .find(|t| t.galley.job.sections[0].format.font_id.family == brush)
        .expect("a title")
}

#[test]
fn the_block_paints_one_shade_the_tracker_its_plan_and_its_why_where_pick_rows_puts_them() {
    let look = Look::default();
    let mut b = block(at(1920, 1080, &look), Some(archmage()));
    (b.plan, b.why) = (Some(PLAY.into()), Some(PickWhy { named: None, text: WHY.into() }));
    let o = on(1920, 1080, look, b);
    let shapes = painted(&o, 1.0);
    let p = placed(&o, 1.0, &shapes);
    let tracker = p.combo.as_ref().expect("a tracker");
    // One shade, the block's: not the tracker's own under it.
    let shade = shades(&shapes);
    assert_eq!(shade.len(), 1, "one shade");
    assert_eq!(shade[0].vertices[0].pos, p.shade.center());
    assert!((shade[0].vertices[1 + 2 * SHADE_SEGMENTS].pos - p.shade.right_center()).length() < 1e-3);
    assert_ne!(p.shade, tracker.shade, "rows added: one ellipse over them");
    assert!(matches!(shapes[0], Shape::Mesh(_)), "the shade first, under everything");
    // The tracker's rows where `pick_rows` stacks them.
    let title = title_ink(&shapes);
    let head = p.head.expect("a head");
    assert_eq!(title.galley.text(), "Archmage loop");
    assert_eq!(title.galley.job.sections[0].format.font_id, fonts::brush(26.0), "26 px at 1080p");
    assert!(
        near(unturned(title).x, head.left())
            && near(unturned(title).y + title.galley.size().y / 2.0, head.center().y)
    );
    assert!((title.angle - TILT.to_radians()).abs() < 1e-6 && title.override_text_color == Some(INK));
    assert_eq!(ink(&shapes, "haste 85 / 220").pos, tracker.track.expect("a goal").min);
    assert_eq!(ink(&shapes, "Keep E at rank 1").pos, tracker.condition.expect("a hold").min);
    let pictures: Vec<Rect> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(pictures, tracker.icons, "the icons");
    // The plan under the icons: regular 13 px window text on 17 px rows, the sans outline and drop.
    let plan = ink_starting(&shapes, "Alternate").expect("the plan");
    assert_eq!(plan.pos, p.plan.expect("its rows").min);
    assert_eq!(plan.override_text_color, Some(TEXT));
    let format = &plan.galley.job.sections[0].format;
    assert_eq!((format.font_id.clone(), format.line_height), (fonts::ui(PLAN_TYPE), Some(PLAN_ROW)));
    assert!(plan.galley.size().x <= 300.0 + 0.01, "inside the plan's column");
    let c = copies(&shapes, plan);
    assert_eq!(c.len(), 10, "a drop, 8 outline copies, the ink");
    assert_eq!(c[0].override_text_color, Some(Color32::from_black_alpha(128)));
    assert!((c[0].pos - plan.pos - vec2(0.0, 2.0)).length() < 1e-4, "a drop 2 px below");
    assert!(
        c[1..9].iter().all(|t| t.override_text_color == Some(OUTLINE) && (t.pos - plan.pos).length() <= 1.5)
    );
    // The why under the plan: regular 13 px quiet.
    let why = ink_starting(&shapes, "Goliath").expect("the why");
    assert_eq!((why.pos, why.override_text_color), (p.why.expect("its rows").min, Some(QUIET)));
    let format = &why.galley.job.sections[0].format;
    assert_eq!((format.font_id.clone(), format.line_height), (fonts::ui(BODY), Some(place::COMBO_LINE)));
    assert!(p.why.unwrap().top() > p.plan.unwrap().bottom(), "stacked as the rules say");
}

#[test]
fn every_shape_of_a_block_lies_inside_its_mask_at_any_size_and_windows_scale() {
    let mut five = Combo {
        title: "Mystic Punch and the Boom and the Bass and every other chain".into(),
        star: true,
        ..archmage()
    };
    five.destiny = true;
    let tracker = |combo: Combo, count: ChainCount| {
        move |at: PickAt| {
            let mut b = block(at, Some(combo.clone()));
            (b.count, b.plan, b.maxed) =
                (Some(count), Some(format!("{PLAY} {PLAY} {PLAY}")), Some("(510 maxed)".into()));
            b.cooldowns = vec!["E 4.9 s".into(), "Q 5.4 s".into(), "W 7.6 s".into()];
            b.why = Some(PickWhy {
                named: Some("Courage of the Colossus chain".into()),
                text: format!("{WHY} {WHY}"),
            });
            b
        }
    };
    let alone = |at: PickAt| PickBlock {
        why: Some(PickWhy { named: Some("Spark Veigar".into()), text: format!("{WHY} {WHY}") }),
        ..block(at, None)
    };
    let blocks: Vec<Box<dyn Fn(PickAt) -> PickBlock>> = vec![
        Box::new(tracker(archmage(), ChainCount { picked: 1, full: 3 })),
        Box::new(tracker(five, ChainCount { picked: 2, full: 5 })),
        Box::new(tracker(long_chain(), ChainCount { picked: 1, full: 6 })),
        // No rows added: the tracker's own shade, its head and needs row the plan's column wide.
        Box::new(|at: PickAt| block(at, Some(chain()))),
        // No play line: its needs wrap, one shade over them.
        Box::new(|at: PickAt| block(at, Some(long_chain()))),
        Box::new(alone),
    ];
    let mut cases = 0;
    for (w, h, size) in [
        (1920, 1080, 100),
        (1024, 576, 100),
        (1280, 720, 100),
        (2560, 1440, 100),
        (1920, 1200, 100),
        (1920, 1080, 140),
        (1024, 640, 75),
    ] {
        let look = look(w, h, size);
        let at = at(w, h, &look);
        let mask = Rect::from_min_size(
            pos2(at.mask.x as f32, at.mask.y as f32),
            vec2(at.mask.w as f32, at.mask.h as f32),
        );
        for make in &blocks {
            for ppp in [1.0, 1.5, 2.0] {
                let shapes = painted(&on(w, h, look, make(at)), ppp);
                assert!(shapes.len() > 10, "{w}x{h} at {size} % @{ppp}");
                for shape in &shapes {
                    let r = shape.visual_bounding_rect();
                    let px = Rect::from_min_max(r.min * ppp, r.max * ppp);
                    assert!(
                        mask.expand(0.01).contains_rect(px),
                        "{w}x{h} at {size} % @{ppp}: {px:?} out of {mask:?}: {shape:?}"
                    );
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 7 * 6 * 3);
}

#[test]
fn a_chain_with_no_rows_added_paints_the_tracker_s_own_shade_once() {
    let look = Look::default();
    let o = on(1920, 1080, look, block(at(1920, 1080, &look), Some(chain())));
    let shapes = painted(&o, 1.0);
    let p = placed(&o, 1.0, &shapes);
    let shade = shades(&shapes);
    assert_eq!(shade.len(), 1, "one shade");
    assert_eq!(p.shade, p.combo.as_ref().expect("a tracker").shade, "the tracker's own");
    assert_eq!(shade[0].vertices[0].pos, p.shade.center());
    assert_eq!(ink(&shapes, "needs Goliath, Tank Engine").pos, p.combo.as_ref().unwrap().track.unwrap().min);
    // Nothing at all to draw: nothing drawn (its mask stays blanked).
    assert!(painted(&on(1920, 1080, look, block(at(1920, 1080, &look), None)), 1.0).is_empty());
}

#[test]
fn a_chain_s_needs_row_shows_the_most_picks_that_fit_the_plan_s_column_beside_a_play_line() {
    for (w, h) in [(1920, 1080), (1024, 576)] {
        let look = Look::default();
        let beside = PickBlock { plan: Some(PLAY.into()), ..block(at(w, h, &look), Some(long_chain())) };
        let o = on(w, h, look, beside);
        let shapes = painted(&o, 1.0);
        let rect = placed(&o, 1.0, &shapes).combo.expect("a tracker").track.expect("the needs row");
        let col = o.pick.as_ref().unwrap().at.col;
        assert!(near(rect.width(), col), "{w}x{h}: {rect:?}, the plan's column wide");
        let row = ink_starting(&shapes, "needs ").expect("the needs row");
        assert_eq!(row.pos, rect.min);
        assert!(row.galley.size().x <= col + 0.01, "{w}x{h}: inside the plan's column");
        let text = row.galley.text();
        assert!(!text.contains('\n') && row.galley.rows.len() == 1, "{w}x{h}: one row beside a play line");
        assert!(near(rect.height(), scale(&o, 1.0).row(COMBO_TRACK, NUMBER)));
        let shown = text.trim_start_matches("needs ").trim_end_matches('…').split(", ").count();
        assert!(text.ends_with('…') && shown < MANY.len(), "{w}x{h}: {text:?}");
        // The row with the first `k` picks whole, as wide as it runs.
        let s = scale(&o, 1.0);
        let whole = |k: usize| {
            let track = Track::Needs {
                picks: MANY[..k].iter().map(|p| p.to_string()).collect(),
                progress: Progress::Far,
            };
            measured(|painter| {
                let wide = Rect::from_min_size(Pos2::ZERO, vec2(10_000.0, rect.height()));
                track_line(painter, &track, wide, s, None).map_or(0.0, |g| g.size().x)
            })
        };
        // The most picks that fit: one more runs past the column; fewer would fit the tracker's.
        assert!(whole(shown + 1) > col, "{w}x{h}: {text:?}: one more pick fits {col}");
        assert!(whole(shown) > s.len(COMBO_WIDTH), "{w}x{h}: {text:?} fits the tracker's column too");
    }
}

#[test]
fn a_chain_with_no_play_line_wraps_its_needs_whole_members_into_rows_under_the_column() {
    for (w, h) in [(1920, 1080), (1024, 576)] {
        let look = Look::default();
        let o = on(w, h, look, block(at(w, h, &look), Some(long_chain())));
        let shapes = painted(&o, 1.0);
        let rect = placed(&o, 1.0, &shapes).combo.expect("a tracker").track.expect("the needs row");
        let row = ink_starting(&shapes, "needs ").expect("the needs row");
        let col = o.pick.as_ref().unwrap().at.col;
        let text = row.galley.text().to_owned();
        let rows: Vec<&str> = text.split('\n').collect();
        assert!(rows.len() > 1 && rows.len() <= NEEDS_ROWS, "{w}x{h}: {text:?}");
        assert_eq!(row.galley.rows.len(), rows.len(), "{w}x{h}: one galley row a line");
        assert!(near(rect.height(), rows.len() as f32 * scale(&o, 1.0).row(COMBO_TRACK, NUMBER)));
        assert_eq!(row.pos, rect.min, "{w}x{h}: at the progress row's top-left");
        assert!(row.galley.size().x <= col + 0.01, "{w}x{h}: inside the plan's column");
        // Whole members, in order, ", " between them, "," at a row's end, flush left.
        let shown = text.trim_start_matches("needs ").trim_end_matches('…').replace(",\n", ", ");
        let shown: Vec<&str> = shown.split(", ").collect();
        assert_eq!(shown, MANY[..shown.len()].to_vec(), "{w}x{h}: {text:?}");
        assert_eq!(text.ends_with('…'), shown.len() < MANY.len(), "{w}x{h}: {text:?}");
        for r in &rows[..rows.len() - 1] {
            assert!(r.ends_with(','), "{w}x{h}: {r:?} continues");
        }
    }
}

#[test]
fn a_wrapped_needs_row_pushes_the_why_down_under_it() {
    // Read off the drawn text, not `placed()` (which takes the rows from the galley).
    for (w, h) in [(1920, 1080), (1024, 576)] {
        let look = Look::default();
        // A hold row sits right under the needs, so it catches a stack that counts one row.
        let chain = Combo { condition: Some("Keep your rank up".into()), ..long_chain() };
        let wrapped = PickBlock {
            why: Some(PickWhy { named: None, text: WHY.into() }),
            ..block(at(w, h, &look), Some(chain))
        };
        let shapes = painted(&on(w, h, look, wrapped), 1.0);
        let needs = ink_starting(&shapes, "needs ").expect("the needs row");
        let why = ink_starting(&shapes, "Goliath, Tank Engine").expect("the why");
        assert!(needs.galley.rows.len() > 1, "{w}x{h}: {:?}", needs.galley.text());
        let bottom = needs.pos.y + needs.galley.size().y;
        assert!(why.pos.y >= bottom - 0.01, "{w}x{h}: the why at {} is under the needs' {bottom}", why.pos.y);
        let hold = ink_starting(&shapes, "Keep your").expect("the hold row");
        assert!(
            hold.pos.y >= bottom - 0.01,
            "{w}x{h}: the hold at {} is under the needs' {bottom}",
            hold.pos.y
        );
    }
}

#[test]
fn asking_for_no_rows_draws_one() {
    let s = Scale::new(1080, 1.0).glanced();
    measured(|painter| {
        let row = s.row(COMBO_TRACK, NUMBER);
        let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
        let big = sans(fonts::strong(s.text(NUMBER)), FAR, row);
        let picks: Vec<String> = MANY.iter().map(|p| p.to_string()).collect();
        let none = needs_line(painter, &picks, &quiet, &big, 276.0, 0);
        let one = needs_line(painter, &picks, &quiet, &big, 276.0, 1);
        assert_eq!(none.1, 1);
        assert_eq!((none.0.text(), none.1), (one.0.text(), one.1));
        Some(())
    })
    .expect("measured");
}

#[test]
fn needs_rows_end_with_an_ellipsis_past_the_cap_and_never_drop_a_member_unseen() {
    let s = Scale::new(1080, 1.0).glanced();
    measured(|painter| {
        let row = s.row(COMBO_TRACK, NUMBER);
        let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
        let big = sans(fonts::strong(s.text(NUMBER)), FAR, row);
        let w = |t: &str, f: &TextFormat| measure(painter, &f.font_id)(t);
        let names = |v: &[&str]| v.iter().map(|p| p.to_string()).collect::<Vec<String>>();
        // Past the cap: "…" after the last that fits.
        let many: Vec<String> = (0..40).map(|i| format!("Augment {i}")).collect();
        let (g, rows) = needs_line(painter, &many, &quiet, &big, 276.0, NEEDS_ROWS);
        assert_eq!(rows, NEEDS_ROWS);
        assert!(g.text().ends_with('…') && g.size().x <= 276.01, "{:?}", g.text());
        // A first member too long for any row, alone: cut inside, one row, nothing after it.
        let long = names(&[&"Supercalifragilistic".repeat(3)]);
        let (g, rows) = needs_line(painter, &long, &quiet, &big, 276.0, NEEDS_ROWS);
        assert_eq!(rows, 1, "{:?}", g.text());
        assert!(g.size().x <= 276.01 && g.text().ends_with('…'), "{:?}", g.text());
        // Too long, with a member after it: cut inside, "…", and the rest ends there.
        let long = names(&[&"Supercalifragilistic".repeat(3), "Goliath"]);
        let (g, _) = needs_line(painter, &long, &quiet, &big, 276.0, NEEDS_ROWS);
        assert!(
            g.size().x <= 276.01 && g.text().ends_with('…') && !g.text().contains("Goliath"),
            "{:?}",
            g.text()
        );
        // A second member that fits a row alone but not with its "," (or its "…" on the last
        // row): never whole and silent. The width is the member's own plus half a comma.
        let wide = "Supercalifragilistic";
        let width = w(wide, &big) + w(",", &quiet) / 2.0;
        let picks = names(&["Goliath", wide, "Tank Engine"]);
        for rows in [2, NEEDS_ROWS] {
            let (g, taken) = needs_line(painter, &picks, &quiet, &big, width, rows);
            let text = g.text();
            assert!(text.starts_with("needs Goliath,\n"), "{rows}: {text:?}");
            assert!(text.ends_with('…') && !text.contains("Tank Engine"), "{rows}: {text:?}");
            assert!(g.size().x <= width + 0.01 && taken == 2, "{rows}: {text:?} in {taken}");
        }
        Some(())
    })
    .expect("measured");
}

#[test]
fn a_first_member_too_long_for_row_one_but_whole_on_a_full_row_starts_on_row_two() {
    let s = Scale::new(1080, 1.0).glanced();
    measured(|painter| {
        let row = s.row(COMBO_TRACK, NUMBER);
        let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
        let big = sans(fonts::strong(s.text(NUMBER)), FAR, row);
        let w = |t: &str, f: &TextFormat| measure(painter, &f.font_id)(t);
        let member = "Empowered By The Faithful";
        let one = vec![member.to_string()];
        // Whole on a row of its own, not after "needs ": "needs" alone, then the member.
        let width = w(member, &big) + 1.0;
        let (g, taken) = needs_line(painter, &one, &quiet, &big, width, NEEDS_ROWS);
        assert_eq!(g.text(), "needs\nEmpowered By The Faithful");
        assert!(taken == 2 && g.size().x <= width, "{taken} rows, {} wide in {width}", g.size().x);
        // On one row it's cut as `track_line` cuts it.
        let (g, taken) = needs_line(painter, &one, &quiet, &big, width, 1);
        let track = Track::Needs { picks: one.clone(), progress: Progress::Far };
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, row));
        let today = track_line(painter, &track, rect, s, None).expect("a row");
        assert_eq!(taken, 1);
        assert_eq!(format!("{:?}", g.job), format!("{:?}", today.job));
        // With a member after it: its "," ends row 2, and Goliath is row 3.
        let two = vec![member.to_string(), "Goliath".to_string()];
        let width = w(member, &big) + w(",", &quiet) + 1.0;
        let (g, taken) = needs_line(painter, &two, &quiet, &big, width, NEEDS_ROWS);
        assert_eq!(g.text(), "needs\nEmpowered By The Faithful,\nGoliath");
        assert!(taken == 3 && g.size().x <= width, "{taken} rows");
        Some(())
    })
    .expect("measured");
}

#[test]
fn needs_that_fit_one_row_or_none_draw_the_row_they_always_did() {
    // Whole on one row, with no picks, or one pick too long: `needs_line` lays out the very job
    // `track_line` does (formats too), so such a chain looks as it did.
    let s = Scale::new(1080, 1.0).glanced();
    let long = "Supercalifragilistic".repeat(3);
    // `chain()`'s two picks fit 240 on one row (about 181 px in egui's default face).
    let lists: [&[&str]; 4] = [&[], &["Goliath"], &["Goliath", "Tank Engine"], &[&long]];
    for width in [240.0, 300.0] {
        for picks in lists {
            let picks: Vec<String> = picks.iter().map(|p| p.to_string()).collect();
            let (rows, now, before) = measured(|painter| {
                let row = s.row(COMBO_TRACK, NUMBER);
                let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
                let big = sans(fonts::strong(s.text(NUMBER)), NEAR, row);
                let (g, rows) = needs_line(painter, &picks, &quiet, &big, width, NEEDS_ROWS);
                let track = Track::Needs { picks: picks.clone(), progress: Progress::Near };
                let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, row));
                let today = track_line(painter, &track, rect, s, None).expect("a row");
                (rows, format!("{:?}", g.job), format!("{:?}", today.job))
            });
            assert_eq!(rows, 1, "{width}: {picks:?} takes one row");
            assert_eq!(now, before, "{width}: {picks:?}");
        }
    }
}

#[test]
fn a_first_pick_that_fits_only_without_the_ellipsis_is_cut_so_the_picks_after_it_still_show() {
    let s = Scale::new(1080, 1.0).glanced();
    measured(|painter| {
        let row = s.row(COMBO_TRACK, NUMBER);
        let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
        let big = sans(fonts::strong(s.text(NUMBER)), FAR, row);
        let w = |t: &str, f: &TextFormat| measure(painter, &f.font_id)(t);
        let first = "Empowered By The Faithful";
        let picks = vec![first.to_string(), "Goliath".to_string()];
        // Room for "needs " and the first pick, not for the "…" after it.
        let width = w("needs ", &quiet) + w(first, &big) + 1.0;
        assert!(width < w("needs ", &quiet) + w(first, &big) + w("…", &quiet), "no room for the …");
        let track = Track::Needs { picks: picks.clone(), progress: Progress::Far };
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, row));
        let line = track_line(painter, &track, rect, s, None).expect("a row");
        assert!(line.text().ends_with('…'), "Goliath goes unseen: {:?}", line.text());
        assert!(line.size().x <= width + 0.01, "{} wide in {width}", line.size().x);
        // As the pick block's one row cuts it.
        let (one, rows) = needs_line(painter, &picks, &quiet, &big, width, 1);
        assert_eq!((rows, format!("{:?}", line.job)), (1, format!("{:?}", one.job)));
        Some(())
    })
    .expect("measured");
}

#[test]
fn a_kept_build_s_block_paints_no_numbers_and_its_rows_below_stay_put() {
    let look = Look::default();
    let mut fresh = block(at(1920, 1080, &look), Some(archmage()));
    (fresh.plan, fresh.why) = (Some(PLAY.into()), Some(PickWhy { named: None, text: WHY.into() }));
    let mut kept = fresh.clone();
    kept.combo.as_mut().unwrap().track = Some(Track::blank(Progress::Far));
    kept.fresh = false;
    let (a, b) = (painted(&on(1920, 1080, look, fresh), 1.0), painted(&on(1920, 1080, look, kept), 1.0));
    assert!(inks(&a).iter().any(|t| t.galley.text() == "haste 85 / 220"));
    assert!(inks(&b).iter().all(|t| !t.galley.text().contains(" / ")), "no numbers, no \" / \"");
    assert!(inks(&b).iter().all(|t| !t.galley.text().is_empty()), "the empty row draws nothing");
    assert_eq!(texts(&a).len(), texts(&b).len() + 10, "only the progress row's text goes");
    for start in ["Keep E", "Alternate", "Goliath"] {
        let (x, y) = (ink_starting(&a, start).unwrap(), ink_starting(&b, start).unwrap());
        assert_eq!(x.pos, y.pos, "{start}: it doesn't move");
    }
    let icons = |s: &[Shape]| {
        s.iter().filter(|s| matches!(s, Shape::Rect(r) if r.brush.is_some())).cloned().collect::<Vec<_>>()
    };
    assert_eq!(icons(&a), icons(&b), "nor do the icons");
    // The marks come from the picks, not the build: a kept build keeps them as they are.
    assert_eq!(circles(&a).len(), 3 + 4 + 4, "one held pip, two needed");
    assert_eq!(circles(&a), circles(&b), "nor do the pips");
}

#[test]
fn held_pips_are_filled_discs_in_the_chain_s_colour_and_needed_ones_open_quiet_rings() {
    let look = Look::default();
    // 1080p, then 1440p and 1.5 pixels a point, where every length is its 1080p length times `u`
    // in points: the marks' scale and the outlines' agree there, and differ from 1080p's.
    for (w, h, ppp) in [(1920, 1080, 1.0), (2560, 1440, 1.0), (1920, 1080, 1.5)] {
        let u = h as f32 / 1080.0 / ppp;
        for (picked, held) in [(1, FAR), (2, NEAR), (3, REACHED)] {
            let case = format!("{w}x{h} @{ppp}, {picked} of 3");
            let mut b = block(at(w, h, &look), Some(archmage()));
            b.count = Some(ChainCount { picked, full: 3 });
            let shapes = painted(&on(w, h, look, b), ppp);
            let c = circles(&shapes);
            // Each pip: its drop, its underlay, then a disc (held) or a disc with a dark centre (needed).
            let mut at = 0;
            let mut pips = Vec::new();
            for k in 0..3 {
                let n = if k < picked { 3 } else { 4 };
                pips.push(&c[at..at + n]);
                at += n;
            }
            assert_eq!(at, c.len(), "{case}: three pips and nothing else");
            let (end, base) = title_end(title_ink(&shapes));
            for (k, pip) in pips.iter().enumerate() {
                let (drop, under, disc) = (pip[0], pip[1], pip[2]);
                let r = PIP / 2.0 * u;
                // The shape first: a filled disc, or a ring 2.2 px thick around a dark centre.
                assert_eq!(pip.len() == 3, (k as u32) < picked, "{case}: pip {k}");
                assert!(near(disc.radius, r) && pip.iter().all(|c| c.stroke.is_empty()), "{case}: pip {k}");
                if let Some(centre) = pip.get(3) {
                    assert!(
                        near(centre.radius, r - 2.2 * u)
                            && centre.fill == OUTLINE
                            && centre.center == disc.center,
                        "{case}: pip {k}: {centre:?}"
                    );
                }
                // Then the colour: held in the chain's state colour, needed quiet.
                assert_eq!(disc.fill, if (k as u32) < picked { held } else { QUIET }, "{case}: pip {k}");
                // The underlay 1.5 px past it and the drop 2 px below, as the outlines are.
                assert_eq!((under.fill, under.center), (OUTLINE, disc.center));
                assert!(near(under.radius, r + 1.5 * u), "{case}: pip {k}: {under:?}");
                assert_eq!(drop.fill, Color32::from_black_alpha(128));
                assert!((drop.center - disc.center - vec2(0.0, 2.0 * u)).length() < 1e-4, "{case}: pip {k}");
                assert!(near(drop.radius, r + 1.5 * u), "{case}: pip {k}: {drop:?}");
                // 11 px after the title, 15 px apart, centres 7 px over the baseline on its −2° line.
                let x = end + (PIP_GAP + k as f32 * PIP_STEP) * u + r;
                let y = base - (x - end) * 2f32.to_radians().tan() - PIP_UP * u;
                assert!(
                    (disc.center - pos2(x, y)).length() < 0.01,
                    "{case}: pip {k} at {:?}, not {:?}",
                    disc.center,
                    pos2(x, y)
                );
            }
        }
    }
    // No count: no marks.
    let mut b = block(at(1920, 1080, &look), Some(archmage()));
    b.count = None;
    assert!(circles(&painted(&on(1920, 1080, look, b), 1.0)).is_empty());
}

/// The pips' ink discs: each pip's third circle (held) and its quiet ring (needed).
fn discs<'a>(c: &[&'a CircleShape]) -> Vec<&'a CircleShape> {
    c.iter().copied().filter(|c| c.fill != OUTLINE && c.fill != Color32::from_black_alpha(128)).collect()
}

#[test]
fn a_long_title_gives_way_to_the_marks_which_are_never_cut() {
    let look = Look::default();
    let long = "Upgrade Sword of Blossoming Dawn and Everything After";
    let mut b = block(at(1920, 1080, &look), Some(Combo { title: long.into(), ..archmage() }));
    b.count = Some(ChainCount { picked: 1, full: 4 });
    let o = on(1920, 1080, look, b);
    let shapes = painted(&o, 1.0);
    let head = placed(&o, 1.0, &shapes).head.expect("a head");
    let title = title_ink(&shapes);
    let text = title.galley.text();
    let kept = text.strip_suffix('…').expect("cut");
    assert!(
        long.starts_with(kept) && long[kept.len()..].starts_with(' ') && !kept.ends_with(' '),
        "{text:?}: at a word"
    );
    let run = PIP_GAP + 3.0 * PIP_STEP + PIP;
    assert!(title.galley.size().x <= head.width() - run + 0.01, "{text:?} leaves the marks their room");
    // The next word wouldn't have fit.
    let next = long[kept.len()..].trim_start().split(' ').next().unwrap();
    let wider = painted(
        &on(
            1920,
            1080,
            look,
            PickBlock {
                combo: Some(Combo { title: format!("{kept} {next}"), ..archmage() }),
                ..o.pick.clone().unwrap()
            },
        ),
        1.0,
    );
    assert!(title_ink(&wider).galley.text().ends_with('…'), "the next word doesn't fit either");
    // Four marks, whole, inside the head.
    let d = discs(&circles(&shapes));
    assert_eq!(d.len(), 4);
    assert!(
        d.iter().all(|c| near(c.radius, PIP / 2.0) && c.center.x + c.radius <= head.right() + 0.01),
        "{d:?}"
    );
}

#[test]
fn a_chain_of_six_writes_its_count_after_the_title_in_words() {
    let look = Look::default();
    for title in ["Bruiser chain", "Upgrade Sword of Blossoming Dawn and Everything After"] {
        let mut b = block(at(1920, 1080, &look), Some(Combo { title: title.into(), ..chain() }));
        b.count = Some(ChainCount { picked: 2, full: 6 });
        let o = on(1920, 1080, look, b);
        let shapes = painted(&o, 1.0);
        assert!(circles(&shapes).is_empty(), "past five: no marks");
        let words = ink(&shapes, "2 of 6");
        let strong = fonts::strong(1.0).family;
        assert_eq!(
            sections(words),
            vec![("2".into(), FAR, NUMBER, strong.clone()), (" of 6".into(), QUIET, BODY, strong)],
            "the number in the chain's state colour, the rest quiet"
        );
        assert_eq!((words.angle, words.override_text_color), (0.0, None), "not turned, each part its colour");
        let (end, base) = title_end(title_ink(&shapes));
        assert!(near(words.pos.x, end + 9.0), "{title}: 9 px after the title");
        assert!(
            near(words.pos.y + crate::overlay::baseline(&words.galley), base),
            "{title}: on its baseline"
        );
        let head = placed(&o, 1.0, &shapes).head.expect("a head");
        assert!(
            words.pos.x + words.galley.size().x <= head.right() + 0.01,
            "{title}: never cut, inside the head"
        );
        assert_eq!(copies(&shapes, words).len(), 10, "the sans outline and drop");
    }
}

/// The title's room in the head of a ✦ chain of five on a `w` × `h` client at `size` percent,
/// when the block fits there: its column less the ✦'s indent and the pips' run.
fn head_room(w: i32, h: i32, size: u32) -> Option<f32> {
    let look = look(w, h, size);
    let at = pick_fits(client(w, h), Layout::Three, &look, Scale::new(h, 1.0))?;
    let s = Scale::new(h, 1.0).sized(look.tracker).glanced();
    let title = pick_title(s);
    Some(at.col - s.len(STAR_TEXT) * title / s.len(TITLE) - place::pick_marks(5, title, s).expect("marks"))
}

#[test]
fn the_narrowest_real_head_keeps_its_five_pips_whole_inside_the_column() {
    // Every screen and tracker size the block fits at: the head with the least room for its title.
    let screens = [
        (1024, 576),
        (1280, 720),
        (1366, 768),
        (1600, 900),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (1024, 640),
        (1280, 800),
        (1440, 900),
        (1680, 1050),
        (1920, 1200),
        (2560, 1600),
        (1024, 768),
        (1440, 1080),
        (1280, 1024),
        (1440, 960),
        (2560, 1080),
        (3440, 1440),
        (5120, 1440),
    ];
    let mut fitting: Vec<(f32, i32, i32, u32)> = Vec::new();
    for (w, h) in screens {
        for size in (75..=145).step_by(5) {
            fitting.extend(head_room(w, h, size).map(|room| (room, w, h, size)));
        }
    }
    fitting.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (room, w, h, size) = fitting[0];
    println!(
        "the narrowest head of {} that fit: {w}x{h} at {size} %, {room:.1} px for the title",
        fitting.len()
    );
    assert!(
        fitting.len() > 100 && room > 40.0,
        "{} fit; the narrowest: {w}x{h} at {size} %, {room} px",
        fitting.len()
    );
    // 1024x640 at 75 %: the tracker's column grown by the floored plan type, 141 px.
    let named = head_room(1024, 640, 75).expect("fits");
    assert!((60.0..61.0).contains(&named), "{named}");
    for (w, h, size) in [(w, h, size), (1024, 640, 75)] {
        let look = look(w, h, size);
        let at = at(w, h, &look);
        let s = Scale::new(h, 1.0).sized(look.tracker).glanced();
        let title = pick_title(s);
        let r = PIP * pip_scale(title, s) / 2.0;
        let room = head_room(w, h, size).expect("fits");
        for name in ["Steel Your Heart chain", "Courage of the Colossus chain", "Ox"] {
            let mut b = block(at, Some(Combo { title: name.into(), star: true, ..archmage() }));
            b.count = Some(ChainCount { picked: 2, full: 5 });
            let o = on(w, h, look, b);
            let shapes = painted(&o, 1.0);
            let head = placed(&o, 1.0, &shapes).head.expect("a head");
            let d = discs(&circles(&shapes));
            let case = format!("{w}x{h} at {size} %, {name}");
            assert_eq!(d.len(), 5, "{case}: five pips");
            assert!(d.iter().all(|c| near(c.radius, r)), "{case}: whole, {r} px");
            let inside = |c: &&CircleShape| {
                c.center.x - c.radius >= head.left() && c.center.x + c.radius <= head.right() + 0.01
            };
            assert!(d.iter().all(inside), "{case}: {d:?} in {head:?}");
            assert!(title_ink(&shapes).galley.size().x <= room + 0.01, "{case}");
        }
    }
}

#[test]
fn a_full_width_head_s_five_pips_stay_in_the_title_row_and_its_ink_margin_at_1080p_and_1440p() {
    // Short words, so the cut title runs to within a word of its room: the turn lifts the last pip most.
    let title = "Oh my oh my oh my oh my oh my oh my oh my oh my oh my oh my oh my oh my";
    for (w, h) in [(1920, 1080), (2560, 1440)] {
        let look = Look::default();
        let mut b = block(at(w, h, &look), Some(Combo { title: title.into(), ..archmage() }));
        b.count = Some(ChainCount { picked: 2, full: 5 });
        let o = on(w, h, look, b);
        let shapes = painted(&o, 1.0);
        let p = placed(&o, 1.0, &shapes);
        let head = p.head.expect("a head");
        let s = scale(&o, 1.0);
        let run = place::pick_marks(5, pick_title(s), s).expect("marks");
        let shown = title_ink(&shapes).galley.size().x;
        assert!(
            shown > head.width() - run - s.len(30.0),
            "{w}x{h}: a full head, {shown} of {}",
            head.width() - run
        );
        let margin = head.expand(s.fixed(5.0));
        let c = circles(&shapes);
        assert_eq!(c.len(), 2 * 3 + 3 * 4);
        for circle in &c {
            let r = Shape::Circle(**circle).visual_bounding_rect();
            assert!(margin.contains_rect(r), "{w}x{h}: {r:?} out of the title row and its margin {margin:?}");
            assert!(p.ink.contains_rect(r), "{w}x{h}: {r:?} out of the ink {:?}", p.ink);
        }
        for d in discs(&c) {
            assert!(d.center.x + d.radius <= head.right() + 0.01, "{w}x{h}: inside the column");
        }
    }
}

#[test]
fn the_cooldowns_ride_the_progress_row_while_it_fits_the_tracker_s_column_else_take_their_own() {
    let look = Look::default();
    let base = |maxed: Option<&str>, cooldowns: &[&str]| {
        let mut b = block(at(1920, 1080, &look), Some(archmage()));
        b.maxed = maxed.map(String::from);
        b.cooldowns = cooldowns.iter().map(|c| c.to_string()).collect();
        b.plan = Some(PLAY.into());
        on(1920, 1080, look, b)
    };
    // "(… maxed)" after the target, then the cooldowns after " · ", in the row's quiet.
    let o = base(Some("(510 maxed)"), &["Q 5.4 s"]);
    let shapes = painted(&o, 1.0);
    let row = ink(&shapes, "haste 85 / 220 (510 maxed) · Q 5.4 s");
    let strong = fonts::strong(1.0).family;
    assert_eq!(
        sections(row),
        vec![
            ("haste ".into(), QUIET, BODY, strong.clone()),
            ("85".into(), FAR, NUMBER, strong.clone()),
            (" / 220 (510 maxed) · Q 5.4 s".into(), QUIET, BODY, strong.clone()),
        ]
    );
    assert!(row.galley.size().x <= COMBO_WIDTH, "it fits the tracker's column");
    let p = placed(&o, 1.0, &shapes);
    assert_eq!(
        (p.cooldowns, row.pos),
        (None, p.combo.as_ref().unwrap().track.unwrap().min),
        "no row of their own"
    );
    // Too long for the tracker's column: their own quiet row under it, each whole; the hold moves down.
    let long = ["E 4.9 s", "Q 5.4 s", "W 7.6 s", "R 98.2 s"];
    let o = base(Some("(510 maxed)"), &long);
    let shapes = painted(&o, 1.0);
    let row = ink(&shapes, "haste 85 / 220 (510 maxed)");
    let own = ink(&shapes, "E 4.9 s, Q 5.4 s, W 7.6 s, R 98.2 s");
    let p = placed(&o, 1.0, &shapes);
    let rect = p.cooldowns.expect("their own row");
    assert_eq!((own.pos, own.override_text_color), (rect.min, Some(QUIET)));
    assert_eq!(sections(own)[0].3, strong, "the row's semibold");
    assert_eq!(rect.top(), p.combo.as_ref().unwrap().track.unwrap().bottom(), "right under the progress row");
    assert_eq!(ink(&shapes, "Keep E at rank 1").pos.y, p.combo.as_ref().unwrap().condition.unwrap().top());
    // The joined row's width, as the painter measures it.
    let joined = |cooldowns: &[&str]| {
        measured(|painter| {
            let s = Scale::new(1080, 1.0);
            let row = Rect::from_min_size(Pos2::ZERO, vec2(COMBO_WIDTH, s.row(COMBO_TRACK, NUMBER)));
            let suffix = format!(" (510 maxed) · {}", cooldowns.join(", "));
            track_line(painter, &archmage().track.unwrap(), row, s, Some(&suffix)).unwrap().size().x
        })
    };
    assert!(joined(&long) > COMBO_WIDTH, "the joined row is wider than the tracker's column");
    assert!(row.galley.size().x <= COMBO_WIDTH);
    // Judged against the tracker's column, not the plan's: a row that fits the plan's 300 px but
    // not the tracker's 240 still gives the cooldowns their own row.
    let mid = ["E 4.9 s", "Q 5.4 s"];
    assert!(joined(&mid) > COMBO_WIDTH && joined(&mid) <= 300.0, "{}", joined(&mid));
    let o = base(Some("(510 maxed)"), &mid);
    let shapes = painted(&o, 1.0);
    assert_eq!(
        ink(&shapes, "E 4.9 s, Q 5.4 s").pos,
        placed(&o, 1.0, &shapes).cooldowns.expect("own row").min
    );
    // A kept build has neither: the empty row, no cooldowns.
    let mut kept = base(None, &[]);
    kept.pick.as_mut().unwrap().combo.as_mut().unwrap().track = Some(Track::blank(Progress::Far));
    let shapes = painted(&kept, 1.0);
    assert!(inks(&shapes).iter().all(|t| !t.galley.text().contains("haste")));
}

/// `f` on a painter whose fonts are laid out.
fn measured<T: Default>(f: impl Fn(&Painter) -> T) -> T {
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces::default());
    let mut out = T::default();
    for frame in 0..2 {
        let mut o = ctx.run_ui(RawInput::default(), |ui| {
            if frame == 1 {
                out = f(ui.painter());
            }
        });
        o.textures_delta.clear();
    }
    out
}

#[test]
fn with_no_tracker_the_named_why_stands_alone_at_the_tracker_s_spot() {
    let look = Look::default();
    let why = PickWhy { named: Some("Spark Veigar".into()), text: WHY.into() };
    let o = on(1920, 1080, look, PickBlock { why: Some(why), ..block(at(1920, 1080, &look), None) });
    let shapes = painted(&o, 1.0);
    let p = placed(&o, 1.0, &shapes);
    let text = ink_starting(&shapes, "Spark Veigar: ").expect("the named why");
    assert_eq!(inks(&shapes).len(), 1, "no title, nothing else");
    assert_eq!(text.pos, pos2(34.0, 360.0), "at the tracker's spot");
    assert_eq!(text.pos, p.why.unwrap().min);
    let s = sections(text);
    assert_eq!(
        (s[0].0.as_str(), s[0].1, &s[0].3),
        ("Spark Veigar: ", TEXT, &fonts::strong(1.0).family),
        "its style in semibold window text"
    );
    assert_eq!((s[1].1, &s[1].3), (QUIET, &fonts::ui(1.0).family), "the why regular and quiet");
    assert_eq!(text.override_text_color, None, "each part its colour");
    assert_eq!(shades(&shapes).len(), 1);
    assert!(circles(&shapes).is_empty(), "no marks without a tracker");
    // A why for another style under a tracker is named the same way.
    let mut b = block(at(1920, 1080, &look), Some(archmage()));
    b.why = Some(PickWhy { named: Some("Big Tahm".into()), text: WHY.into() });
    let shapes = painted(&on(1920, 1080, look, b), 1.0);
    assert_eq!(sections(ink_starting(&shapes, "Big Tahm: ").expect("named"))[0].1, TEXT);
}

#[test]
fn every_row_of_the_block_keeps_to_the_glance_floor_and_its_title_to_its_own() {
    let b = |w: i32, h: i32, look: Look| {
        let mut b = block(at(w, h, &look), Some(Combo { star: true, ..archmage() }));
        (b.plan, b.maxed) = (Some(PLAY.into()), Some("(510 maxed)".into()));
        b.cooldowns = vec!["E 4.9 s".into(), "Q 5.4 s".into(), "W 7.6 s".into(), "R 98.2 s".into()];
        b.why = Some(PickWhy { named: Some("Big Tahm".into()), text: WHY.into() });
        on(w, h, look, b)
    };
    let brush = fonts::brush(1.0).family;
    for (o, ppp, title) in [
        (b(1024, 576, Look::default()), 1.0, 16.0),
        (b(1024, 576, Look::default()), 1.5, 16.0),
        (b(1920, 1080, look(1920, 1080, 75)), 1.0, 19.5),
        (b(1280, 720, Look::default()), 1.25, 26.0 * 720.0 / 1080.0),
    ] {
        let shapes = painted(&o, ppp);
        let all: Vec<_> = inks(&shapes).iter().flat_map(|t| sections(t)).collect();
        assert!(all.len() > 8, "{:?}", o.client);
        for (text, _, size, family) in &all {
            let px = size * ppp;
            if *family == brush {
                assert!(near(px, title), "{:?} @{ppp}: the title {px} px", o.client);
            } else {
                assert!(px >= 12.0 - 1e-3, "{:?} @{ppp}: {text:?} at {px} px", o.client);
            }
        }
    }
    // The fight at 75 % keeps today's 10 px floor; the pick's rows, 12.
    let s = Scale::new(1080, 1.0).sized(75);
    assert_eq!((s.text(BODY), s.glanced().text(BODY)), (10.0, 12.0));
}

#[test]
fn the_word_cut_keeps_whole_rows_balanced_and_cuts_at_a_word_past_its_rows() {
    let col = 300.0;
    let font = fonts::ui(13.0);
    let too_long = format!("{WHY} {WHY} {WHY} {WHY}");
    let (short, two, cut, narrower, next) = measured(|painter| {
        let rows =
            |text: &str, w: f32| painter.layout_job(sentence(None, text, &font, TEXT, None, w)).rows.len();
        let short = wrap(painter, None, "Grow huge", &font, col, PLAN_ROWS);
        let two = wrap(painter, None, PLAY, &font, col, PLAN_ROWS);
        let cut = wrap(painter, None, &too_long, &font, col, PLAN_ROWS);
        let narrower = (rows(&two.text, two.width - 0.5), rows(&cut.text, cut.width - 0.5), rows(PLAY, col));
        // The cut keeps the most words: one more and it takes five rows.
        let kept = cut.text.trim_end_matches('…');
        let more = too_long[kept.len()..].trim_start().split(' ').next().unwrap_or_default();
        let next = rows(&format!("{kept} {more}…"), col);
        (Some(short), Some(two), Some(cut), narrower, next)
    });
    let short = short.unwrap();
    assert_eq!(
        short,
        Wrap { text: "Grow huge".into(), width: col, rows: 1, whole: true },
        "one row: whole, unbalanced"
    );
    let two = two.unwrap();
    assert!(two.whole && two.text == PLAY && two.rows == narrower.2 && two.rows >= 2, "{two:?}");
    assert!(
        two.width < col && narrower.0 > two.rows,
        "balanced: the narrowest wrap with its rows: {two:?} {narrower:?}"
    );
    let cut = cut.unwrap();
    assert!(!cut.whole && cut.rows == PLAN_ROWS, "{cut:?}");
    let kept = cut.text.strip_suffix('…').expect("dots");
    assert!(
        too_long.starts_with(kept) && !kept.ends_with(' ') && too_long[kept.len()..].starts_with(' '),
        "at a word: {cut:?}"
    );
    assert_eq!(next, PLAN_ROWS + 1, "the most words that fit");
    assert!(cut.width < col && narrower.1 > PLAN_ROWS, "balanced on its four rows: {cut:?}");
    assert_eq!(WHY_ROWS, PLAN_ROWS);
}

#[test]
fn the_cut_is_kept_in_egui_s_memory_by_sentence_width_size_and_face_and_cleared_past_64() {
    let ctx = Context::default();
    fonts::install(&ctx, UiFaces::default());
    let kept = |ctx: &Context| ctx.data_mut(|d| d.get_temp::<Wraps>(wraps_id())).map_or(0, |w| w.0.len());
    for frame in 0..2 {
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let painter = ui.painter();
            if frame == 0 {
                return;
            }
            let font = fonts::ui(13.0);
            let first = wrap(painter, None, PLAY, &font, 300.0, 4);
            assert_eq!((kept(painter.ctx()), first.text.as_str()), (1, PLAY));
            // Found, not laid out again: a wrap planted under its key comes back as it is.
            let planted = Wrap { text: "planted".into(), width: 1.0, rows: 9, whole: false };
            painter.ctx().data_mut(|d| {
                let kept = &mut d.get_temp_mut_or_default::<Wraps>(wraps_id()).0;
                *kept.values_mut().next().expect("one kept") = planted.clone();
            });
            assert_eq!(wrap(painter, None, PLAY, &font, 300.0, 4), planted, "found, not laid out again");
            assert_eq!(kept(painter.ctx()), 1);
            // Each of these is another entry: the style's name, the width, the size, the face.
            wrap(painter, Some("Big Tahm"), PLAY, &font, 300.0, 4);
            wrap(painter, None, PLAY, &font, 299.0, 4);
            wrap(painter, None, PLAY, &fonts::ui(12.0), 300.0, 4);
            wrap(painter, None, PLAY, &fonts::strong(13.0), 300.0, 4);
            assert_eq!(kept(painter.ctx()), 5);
            for k in 5..WRAPS {
                wrap(painter, None, &format!("{PLAY} {k}"), &font, 300.0, 4);
            }
            assert_eq!(kept(painter.ctx()), WRAPS, "64 kept");
            wrap(painter, None, "one more", &font, 300.0, 4);
            assert_eq!(kept(painter.ctx()), 1, "past 64, cleared whole");
        });
        out.textures_delta.clear();
    }
    assert_eq!(WRAPS, 64);
}

/// A why far too long for four rows, so the check is seen to fail.
const TOO_LONG: &str = "Shield of Durand charges in place like a channel, so Don't Change the Channel adds \
                        shields; Bread And Jam brings W back, and every other augment you pick on the way \
                        makes it longer, until no block could hold it in four rows of any column you could \
                        give it.";

#[test]
fn every_shipped_play_line_and_why_fits_whole_in_four_rows_at_1080p_and_576p_cuts_are_counted() {
    // Measured in the sans `UiFaces::default()` installs; Windows draws Segoe UI, which the 8 %
    // spare (`col × 0.92`) holds, as the lines above the cards do.
    let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
        .expect("the shipped list loads");
    let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let plans: Vec<String> = list.styles.iter().map(|s| one(&s.play)).filter(|p| !p.is_empty()).collect();
    let whys: Vec<(String, String)> = list
        .styles
        .iter()
        .filter(|s| !s.why.trim().is_empty())
        .map(|s| (s.name.clone(), s.why.clone()))
        .collect();
    // The list ships 55 hand styles (seven dropped in 2026-12); 50 still measures every cut.
    assert!(plans.len() >= 50 && whys.len() >= 50, "{} plans, {} whys", plans.len(), whys.len());
    // Each client's cuts: plans, whys alone, whys named by their style, the hold line, the control.
    let counts = |w: i32, h: i32| {
        let s = Scale::new(h, 1.0).glanced();
        let col = at(w, h, &Look::default()).col * 0.92;
        let tc = s.len(COMBO_WIDTH) * 0.92;
        measured(|painter| {
            let (plan, why) = (fonts::ui(s.text(PLAN_TYPE)), fonts::ui(s.text(BODY)));
            let cut = |name: Option<&str>, text: &str, font: &FontId| {
                !wrap(painter, name, text, font, col, 4).whole
            };
            let plans: Vec<&String> = plans.iter().filter(|p| cut(None, p, &plan)).collect();
            let alone: Vec<&String> =
                whys.iter().filter(|(_, w)| cut(None, w, &why)).map(|(n, _)| n).collect();
            let named: Vec<&String> =
                whys.iter().filter(|(n, w)| cut(Some(n), w, &why)).map(|(n, _)| n).collect();
            let (hold, _) = fonts::strong_italic(painter.ctx(), s.text(BODY));
            let hold = crate::overlay::cut(LOOP_TIP, tc, measure(painter, &hold)) != LOOP_TIP;
            let control = cut(None, TOO_LONG, &why);
            Some((
                plans.len(),
                alone.len(),
                named.len(),
                hold,
                control,
                format!("{plans:?} {alone:?} {named:?}"),
            ))
        })
        .expect("measured")
    };
    let (plans_cut, alone, named, hold, control, which) = counts(1920, 1080);
    let (p, w) = (plans.len(), whys.len());
    println!(
        "1080p, col × 0.92: plans cut {plans_cut} of {p}, whys {alone} of {w}, named {named}; hold: {hold}"
    );
    assert!(control, "a why too long for four rows is cut: the check is seen to fail");
    assert_eq!((plans_cut, alone, named, hold), (0, 0, 0, false), "at 1080p every line is whole: {which}");
    let (plans_cut, alone, named, hold, control, _) = counts(1024, 576);
    println!(
        "576p, col × 0.92: plans cut {plans_cut} of {p}, whys {alone} of {w}, named {named}; hold: {hold}"
    );
    assert!(control);
    // A style with no play line says what's left in its needs row: the members left after its
    // first pick, at 1080p and 100 %, in the plan's column (× 0.92) and the tracker's 240 before.
    let pack = augur_core::pack::DataPack::from_json(include_str!("../../../data/starter.json"))
        .expect("the shipped pack loads");
    let mut fitted = list.clone();
    fitted.retain_known(&pack);
    let styles_left: Vec<(String, Vec<String>)> = fitted
        .styles
        .iter()
        .filter(|s| s.play.trim().is_empty() && s.full > 1)
        .map(|s| {
            let members = s.core.iter().chain(&s.support).skip(1);
            (
                s.name.clone(),
                members.filter_map(|id| pack.augment(*id).map(|a| a.name.clone())).collect::<Vec<_>>(),
            )
        })
        .filter(|(_, left)| !left.is_empty())
        .collect();
    let left: Vec<Vec<String>> = styles_left.iter().map(|(_, l)| l.clone()).collect();
    assert!(left.len() >= 200, "{} needs rows", left.len());
    // The one-row "before" in `height`'s own scale and column.
    let before = |height: i32, width: f32| {
        let s = Scale::new(height, 1.0).glanced();
        measured(|painter| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, s.row(COMBO_TRACK, NUMBER)));
            let cut = |picks: &Vec<String>| {
                let track = Track::Needs { picks: picks.clone(), progress: Progress::Far };
                let line = track_line(painter, &track, rect, s, None).expect("a row");
                line.text() != format!("needs {}", picks.join(", "))
            };
            Some(left.iter().filter(|picks| cut(picks)).count())
        })
        .expect("measured")
    };
    let s = Scale::new(1080, 1.0).glanced();
    let col = at(1920, 1080, &Look::default()).col * 0.92;
    let (n, wide, narrow) = (left.len(), before(1080, col), before(1080, s.len(COMBO_WIDTH)));
    println!(
        "1080p needs rows, {n} styles with no play line: in col × 0.92 ({col}) {} whole, {wide} cut; \
         in the tracker's 240 {} whole, {narrow} cut",
        n - wide,
        n - narrow
    );
    assert!(wide <= narrow, "the plan's column cuts no more rows than the tracker's");
    // After: `needs_line` wraps them onto up to `NEEDS_ROWS` rows, as the painter does. Whole = the
    // text with ",\n" turned into ", " (and a lone "needs\n" into "needs ") is every pick; the
    // rows each takes are counted.
    let wrapped = |height: i32, width: f32| {
        let s = Scale::new(height, 1.0).glanced();
        measured(|painter| {
            let row = s.row(COMBO_TRACK, NUMBER);
            let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
            let big = sans(fonts::strong(s.text(NUMBER)), progress_color(Progress::Far), row);
            let mut used = [0usize; NEEDS_ROWS + 1];
            let mut cut = 0;
            let mut by_rows: Vec<(usize, &str)> = vec![];
            for (name, picks) in &styles_left {
                let (g, rows) = needs_line(painter, picks, &quiet, &big, width, NEEDS_ROWS);
                used[rows] += 1;
                by_rows.push((rows, name));
                if g.text().replace(",\n", ", ").replace("needs\n", "needs ")
                    != format!("needs {}", picks.join(", "))
                {
                    cut += 1;
                }
            }
            let names = |k: usize| {
                by_rows.iter().filter(|(r, _)| *r == k).map(|(_, n)| n.to_string()).collect::<Vec<_>>()
            };
            Some((cut, used, names(2), (3..=NEEDS_ROWS).flat_map(names).collect::<Vec<_>>()))
        })
        .expect("measured")
    };
    for (height, col, label) in
        [(1080, col, "1080p"), (576, at(1024, 576, &Look::default()).col * 0.92, "576p")]
    {
        let (cut, used, _, _) = wrapped(height, col);
        let one_row = before(height, col);
        println!(
            "{label} needs rows, {n} styles with no play line: 1 row {} whole / {one_row} cut; in {NEEDS_ROWS} rows {} / {cut} \
             (rows 1: {}, 2: {}, 3: {}, 4: {})",
            n - one_row,
            n - cut,
            used[1],
            used[2],
            used[3],
            used[4]
        );
        if height == 1080 {
            assert_eq!(cut, 0, "at 1080p every style's needs are whole in {NEEDS_ROWS} rows");
        }
    }
    // Candidates for a preview scene, at 1080p in the full column (egui's default face; the
    // previews' DejaVu Sans Bold runs about 28 % wider).
    let (_, _, mut two, mut more) = wrapped(1080, at(1920, 1080, &Look::default()).col);
    for names in [&mut two, &mut more] {
        names.sort();
        names.dedup();
    }
    println!("1080p, full column: 2 rows {two:?}; 3+ rows {more:?}");
}
