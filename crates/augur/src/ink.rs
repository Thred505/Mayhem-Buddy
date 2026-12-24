//! The overlay's own ink: every rect it paints in, from its model (`Overlay`) and the painter's own
//! placement (`augur_ui::place`), so the card reader can blank it out of a capture. Windows keeps
//! the overlay out of captures when it can (`exclude`); when it can't, this keeps the overlay from
//! ever reading its own marks: a note naming an augment must never count as a card.
//!
//! Pure: rects in screen pixels, then in a capture's pixels.

use augur_core::bench::Label;
use augur_core::combo::Combo;
use augur_core::geometry::Rect;
use augur_core::overlay::{Card, Look, Overlay, PickBlock};
use augur_ui::place::{self, GRADE_CELL, RATE_SIZE, RATE_WIDTH, STROKE_BOX, Scale};
use egui::{pos2, vec2};
use std::time::{Duration, Instant};

/// After the overlay changes, its old ink is still blanked this long: the overlay window draws the
/// change a moment after the game loop publishes it.
pub const CARRY: Duration = Duration::from_secs(1);

/// Every rect `overlay` paints in, in screen pixels, each grown by `place::MARGIN` and out to whole
/// pixels (`place::mask_rect`). It goes by the same rules as the painter
/// (`augur_ui::overlay::paint`): a strip per card, the lines above the cards with cards, the combo
/// tracker without them, each at its size; the tracker at its spot; the pick block's mask as it
/// comes; and in champion select each bench label's line box, at its own size.
pub fn of(overlay: &Overlay) -> Vec<Rect> {
    // Every part of the model, named: a part added to `Overlay` doesn't build until its ink is here.
    let Overlay { client, cards, row, under, combo, bench, look, pick } = overlay;
    // Every look draws inside the same rects, so only the sizes and the spot count here.
    let Look { cards: card_size, card_look: _, tracker: tracker_size, tracker_at } = *look;
    let base = Scale::new(client.h, 1.0);
    let s = base.sized(card_size);
    let at = |r: egui::Rect| place::mask_rect(r, base, *client);
    let mut ink = Vec::new();
    for card in cards {
        // A card's strip holds all of its marks, whatever they say.
        let Card { frame, grade: _, win_rate: _, note: _, destiny: _ } = card;
        let m = place::card(*frame, s);
        let grade = egui::Rect::from_center_size(m.grade, vec2(s.len(GRADE_CELL.x), s.len(GRADE_CELL.y)));
        let stroke = egui::Rect::from_min_size(m.stroke, vec2(s.len(STROKE_BOX.x), s.len(STROKE_BOX.y)));
        let rate = egui::Rect::from_min_size(m.rate, vec2(s.len(RATE_WIDTH), s.len(RATE_SIZE)));
        ink.push(at(m.scrim.union(grade).union(stroke).union(rate).union(m.note)));
    }
    if let Some(row) = row
        && !cards.is_empty()
        && !under.is_empty()
    {
        let u = place::lines(*row, under.len(), s);
        let text = u.rows.iter().fold(u.shade, |all, (top, height)| {
            let line =
                egui::Rect::from_min_size(pos2(u.center - u.width / 2.0, *top), vec2(u.width, *height));
            all.union(line)
        });
        ink.push(at(text));
    }
    if cards.is_empty()
        && let Some(tracker) = combo
    {
        // Every part of the tracker, named, for the same reason: `combo_bounds` has to hold it.
        let Combo {
            title: _,
            star: _,
            track: _,
            condition: _,
            tip: _,
            items: _,
            rows: _,
            expanded: _,
            destiny: _,
            counts: _,
            leads: _,
            destiny_ids: _,
        } = tracker;
        // Its shade too, which runs off the screen's left edge; `in_capture` cuts it.
        ink.push(at(place::combo_bounds_at(tracker, base.sized(tracker_size), tracker_at)));
    }
    if let Some(block) = pick {
        // Every part of the block, named: its mask is the largest block's, which has to hold them.
        let PickBlock { at, combo: _, count: _, plan: _, maxed: _, cooldowns: _, fresh: _, why: _ } = block;
        // Already grown and whole, in client pixels: only moved onto the screen.
        let Rect { x, y, .. } = at.mask;
        ink.push(Rect { x: client.x.saturating_add(x), y: client.y.saturating_add(y), ..at.mask });
    }
    // The bench's win rates, over the League client in champion select: each label's line box.
    for label in bench {
        let Label { slot, rate: _ } = label;
        ink.push(at(place::bench(*slot, base).line));
    }
    ink
}

/// `rects` (screen pixels) in the pixels of a capture of `cap`, cut to it; those outside it go.
/// The sums are in `i64`, where no rect can overflow them; each cut value lies in the capture, so
/// it fits back in `i32`.
pub fn in_capture(rects: &[Rect], cap: Rect) -> Vec<Rect> {
    let (cx, cy, cw, ch) = (i64::from(cap.x), i64::from(cap.y), i64::from(cap.w), i64::from(cap.h));
    rects
        .iter()
        .filter_map(|r| {
            let (x, y) = (i64::from(r.x) - cx, i64::from(r.y) - cy);
            let (x0, y0) = (x.clamp(0, cw), y.clamp(0, ch));
            let (x1, y1) = ((x + i64::from(r.w)).clamp(0, cw), (y + i64::from(r.h)).clamp(0, ch));
            (x1 > x0 && y1 > y0).then(|| Rect {
                x: x0 as i32,
                y: y0 as i32,
                w: (x1 - x0) as i32,
                h: (y1 - y0) as i32,
            })
        })
        .collect()
}

/// Blank `rects` (capture pixels, inside it) to opaque black in `bgra`, a capture `w` pixels wide.
/// A rect past the buffer is cut to it.
pub fn blank(bgra: &mut [u8], w: u32, rects: &[Rect]) {
    let w = w as usize;
    let h = bgra.len() / 4 / w.max(1);
    for r in rects {
        let (x0, y0) = ((r.x.max(0) as usize).min(w), (r.y.max(0) as usize).min(h));
        let x1 = (r.x.saturating_add(r.w).max(0) as usize).clamp(x0, w);
        let y1 = (r.y.saturating_add(r.h).max(0) as usize).clamp(y0, h);
        for y in y0..y1 {
            for px in bgra[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) {
                px.copy_from_slice(&[0, 0, 0, 255]);
            }
        }
    }
}

/// What the overlay drew lately, for the blanking: the overlay on screen now, and the ink of the
/// ones before it for `CARRY` after each change.
#[derive(Debug, Default)]
pub struct Ink {
    shown: Overlay,
    /// Old ink, when it went, and whether it was drawn with cards.
    carried: Vec<(Vec<Rect>, Instant, bool)>,
}

impl Ink {
    /// The rects to blank at `now` (screen pixels), with `current` the overlay on screen.
    /// Ink drawn without cards goes as soon as the cards are up: they win, the overlay draws
    /// nothing else with them, and their titles have to be read at once, also where the panel was.
    pub fn at(&mut self, current: &Overlay, now: Instant) -> Vec<Rect> {
        if *current != self.shown {
            let old = std::mem::replace(&mut self.shown, current.clone());
            self.carried.push((of(&old), now, !old.cards.is_empty()));
        }
        let cards = !current.cards.is_empty();
        self.carried.retain(|(_, went, with_cards)| {
            now.saturating_duration_since(*went) < CARRY && (*with_cards || !cards)
        });
        let mut ink = of(current);
        ink.extend(self.carried.iter().rev().flat_map(|(rects, _, _)| rects.iter().copied()));
        ink
    }

    /// Whether the last `at` blanks card marks: the overlay's now, or ones still carried. Their
    /// strips cover the rows the pixel check reads.
    pub fn cards_blanked(&self) -> bool {
        !self.shown.cards.is_empty() || self.carried.iter().any(|(_, _, with_cards)| *with_cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::builds::{PathRow, RowItem};
    use augur_core::combo::{ChainCount, Lead, Progress, Track};
    use augur_core::geometry::{Layout, PickAt, band_rows, capture_rect, card_frames, click_areas};
    use augur_core::icons::Icons;
    use augur_core::notes::DestinyChoice;
    use augur_core::overlay::{Grade, Item, PickWhy};
    use augur_core::presence::RIM_ROWS;
    use augur_core::settings::{CARD_SIZES, CardLook, Choice, STEP, TRACKER_SIZES};
    use augur_ui::fonts::{self, UiFaces};
    use augur_ui::overlay::{ItemIcons, paint};
    use egui::{Context, Pos2, RawInput, Shape, ViewportId};
    use std::collections::BTreeMap;

    /// 1080p, 1440p, 21:9 and 32:9, as the painter's tests.
    const SCREENS: [(i32, i32); 5] = [(1920, 1080), (2560, 1440), (2560, 1080), (3440, 1440), (5120, 1440)];
    /// A long note, so the painter fills both of its rows.
    const NOTE: &str = "Strong with Goliath and Symphony of War, feeds Mystic Punch";

    fn client(w: i32, h: i32) -> Rect {
        Rect { x: 0, y: 0, w, h }
    }

    /// Cards up: every card lettered, rated and noted, and two lines above them. The few-games card
    /// and the last are Weapon of Destiny's, its two candidates' icons and rates in the note's place
    /// (on the note's first row).
    fn with_cards(c: Rect, layout: Layout) -> Overlay {
        let frames = card_frames(Rect { x: 0, y: 0, ..c }, layout);
        let last = frames.len() - 1;
        let row = Rect { w: frames[last].x + frames[last].w - frames[0].x, ..frames[0] };
        let choice = |id, name: &str, rate| DestinyChoice { item: Item { id, name: name.into() }, rate };
        let destiny = vec![choice(4629, "Cosmic Drive", Some(5290)), choice(3118, "Malignance", Some(5140))];
        let cards = frames
            .into_iter()
            .enumerate()
            .map(|(k, frame)| Card {
                frame,
                grade: if k == 1 { Grade::FewGames } else { Grade::Letter('S') },
                win_rate: Some(54.2),
                note: Some(NOTE.into()),
                destiny: if k == 1 || k == last { destiny.clone() } else { vec![] },
            })
            .collect();
        Overlay {
            client: c,
            cards,
            row: Some(row),
            under: vec![
                "Unlocks Punch loop with Mystic Punch".into(),
                "Builds Missile loop · haste 85 / 220".into(),
            ],
            combo: None,
            bench: Vec::new(),
            look: Look::default(),
            pick: None,
        }
    }

    /// The bench's win rates under all ten portraits of a League client `c` big.
    fn benched(c: Rect) -> Overlay {
        let slots = augur_core::bench::slots(Rect { x: 0, y: 0, ..c });
        let bench = slots.into_iter().map(|slot| Label { slot, rate: 56.4 }).collect();
        Overlay { client: c, bench, ..Overlay::default() }
    }

    #[test]
    fn a_rect_wider_than_any_screen_is_cut_at_the_capture_s_edges() {
        // Partly inside, each cut at the far edge; the wide one's right edge, moved into the capture,
        // is past what an i32 holds.
        let cap = Rect { x: -100, y: 100, w: 1920, h: 1080 };
        let wide = Rect { x: 0, y: 150, w: i32::MAX, h: 30 };
        let tall = Rect { x: 200, y: 0, w: 40, h: i32::MAX };
        assert_eq!(
            in_capture(&[wide, tall], cap),
            vec![Rect { x: 100, y: 50, w: 1820, h: 30 }, Rect { x: 300, y: 0, w: 40, h: 1080 }]
        );
    }

    #[test]
    fn a_rect_far_outside_the_capture_is_cut_to_nothing_without_overflow() {
        let cap = Rect { x: -100, y: 100, w: 1920, h: 1080 };
        let far_left = Rect { x: i32::MIN + 10, y: i32::MIN + 10, w: 50, h: 50 };
        let far_right = Rect { x: i32::MAX - 10, y: i32::MAX - 10, w: 50, h: 50 };
        assert_eq!(in_capture(&[far_left, far_right], cap), vec![]);
    }

    #[test]
    fn the_ink_holds_the_bench_labels_at_every_client_size() {
        for (w, h) in [(1024, 576), (1280, 720), (1600, 900), (1920, 1080), (2560, 1440)] {
            let c = Rect { x: 448, y: 232, w, h };
            let o = benched(c);
            let ink = of(&o);
            assert_eq!(ink.len(), 10, "{w}x{h}: one rect a label");
            let shapes = painted(&Overlay { client: client(w, h), ..o.clone() });
            assert_eq!(shapes.len(), 100, "{w}x{h}: ten copies a label");
            for r in shapes {
                assert!(inside(r, &ink, (c.x, c.y)), "{w}x{h}: {r:?} outside {ink:?}");
            }
        }
    }

    /// The combo tracker at its largest when `expanded` (a ✦ style, a goal, the rank to hold, a
    /// long tip and four items), and compact while fighting.
    fn tracker(c: Rect, expanded: bool) -> Overlay {
        let item = |id, name: &str| Item { id, name: name.into() };
        Overlay {
            client: c,
            combo: Some(Combo {
                title: "Missile loop with a long style name that runs past the column".into(),
                star: true,
                track: Some(Track::Stat {
                    label: "haste".into(),
                    now: "85".into(),
                    target: "255".into(),
                    progress: Progress::Far,
                }),
                condition: Some("Keep Q at rank 1".into()),
                tip: Some(NOTE.repeat(2)),
                items: vec![
                    item(4629, "Cosmic Drive"),
                    item(3118, "Malignance"),
                    item(3089, "Rabadon's Deathcap and a name too long for the column"),
                    item(3157, "Zhonya's Hourglass"),
                ],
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

    /// The expanded tracker with two path rows: Weapon of Destiny's item first on the first, two of
    /// its items owned and the widest ± ("+10.0%"); the second with three items and a ± below zero.
    /// Then the same with a play style's own items, which have no ±, on the first row. Then the
    /// first again with row two led by Weapon of Destiny's other candidate, not yet held, so both
    /// rows' first icons glow.
    fn with_rows(c: Rect) -> [Overlay; 3] {
        let row = |items: &[(i64, &str, bool)], lift| PathRow {
            items: items
                .iter()
                .map(|&(id, name, owned)| RowItem { item: Item { id, name: name.into() }, owned })
                .collect(),
            lift,
            popular: false,
        };
        let first =
            [(4629, "Cosmic Drive", false), (3118, "Malignance", true), (3089, "Rabadon's Deathcap", true)];
        let paths = vec![
            row(&[&first[..], &[(3157, "Zhonya's Hourglass", false)]].concat(), Some(100)),
            row(
                &[
                    (3118, "Malignance", true),
                    (3089, "Rabadon's Deathcap", true),
                    (3135, "Void Staff", false),
                ],
                Some(-14),
            ),
        ];
        let mut destiny = tracker(c, true);
        let combo = destiny.combo.as_mut().unwrap();
        (combo.rows, combo.destiny) = (paths.clone(), true);
        let mut style = tracker(c, true);
        let combo = style.combo.as_mut().unwrap();
        combo.rows = vec![row(&first, None), paths[0].clone()];
        let mut other = destiny.clone();
        let combo = other.combo.as_mut().unwrap();
        combo.rows[1].items[0].owned = false;
        combo.destiny_ids = vec![4629, 3118];
        [destiny, style, other]
    }

    /// The "Start" tracker after the first pick: the title and a row per item, two of them counted.
    fn start(c: Rect) -> Overlay {
        let mut o = tracker(c, true);
        let combo = o.combo.as_mut().unwrap();
        (combo.title, combo.star, combo.track, combo.condition, combo.tip) =
            ("Start".into(), false, None, None, None);
        combo.counts = vec![2, 1, 2, 1];
        o
    }

    fn png(side: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 120, 40, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// The icons the test trackers show.
    fn test_icons() -> ItemIcons {
        let png = BTreeMap::from([4629, 3118, 3089, 3157, 3135].map(|id| (id, png(48))));
        ItemIcons::new(Icons { version: 1, png })
    }

    /// The real painter at 1 pixel per point, with the overlay's fonts and the test icons, kept
    /// from paint to paint: installing the fonts and decoding the icons are most of a paint's cost.
    struct Paints {
        ctx: Context,
        icons: ItemIcons,
    }

    impl Paints {
        fn new() -> Paints {
            let ctx = Context::default();
            fonts::install(&ctx, UiFaces::default());
            // The fonts take effect at the next pass.
            let mut out = ctx.run_ui(RawInput::default(), |_| {});
            out.textures_delta.clear();
            Paints { ctx, icons: test_icons() }
        }

        /// Each shape's bounds as the painter draws `overlay`, in client pixels.
        fn of(&mut self, overlay: &Overlay) -> Vec<egui::Rect> {
            self.at(overlay, 1.0)
        }

        /// The same on a window of `ppp` pixels per point: each shape's bounds in client pixels (the
        /// painter's points times `ppp`).
        fn at(&mut self, overlay: &Overlay, ppp: f32) -> Vec<egui::Rect> {
            let size = vec2(overlay.client.w as f32, overlay.client.h as f32) / ppp;
            let mut input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
            let icons = &mut self.icons;
            let mut out = self.ctx.run_ui(input, |ui| paint(ui.painter(), overlay, icons));
            out.textures_delta.clear();
            let shapes: Vec<Shape> = out.shapes.into_iter().map(|c| c.shape).collect();
            let bounds = shapes.iter().map(Shape::visual_bounding_rect).filter(|r| r.is_positive());
            bounds.map(|r| egui::Rect::from_min_max(r.min * ppp, r.max * ppp)).collect()
        }
    }

    /// What the real painter draws for `overlay` at 1 pixel per point: each shape's bounds, in
    /// client pixels.
    fn painted(overlay: &Overlay) -> Vec<egui::Rect> {
        Paints::new().of(overlay)
    }

    #[test]
    fn one_pass_after_the_warm_up_paints_what_two_fresh_passes_do() {
        // `Paints` is what the ink tests check against: it must miss no shape.
        let c = client(1920, 1080);
        let mut paints = Paints::new();
        for o in [with_cards(c, Layout::Three), tracker(c, true)] {
            // Fonts installed, no warm-up: the first pass doesn't have them yet.
            let ctx = Context::default();
            fonts::install(&ctx, UiFaces::default());
            let mut fresh = Paints { ctx, icons: test_icons() };
            let _ = fresh.of(&o);
            assert_eq!(paints.of(&o), fresh.of(&o));
        }
    }

    fn inside(r: egui::Rect, ink: &[Rect], at: (i32, i32)) -> bool {
        ink.iter().any(|i| {
            let (x0, y0) = ((i.x - at.0) as f32, (i.y - at.1) as f32);
            r.min.x >= x0 && r.min.y >= y0 && r.max.x <= x0 + i.w as f32 && r.max.y <= y0 + i.h as f32
        })
    }

    /// Every look of the card notes at every size.
    fn card_looks() -> Vec<Look> {
        let sizes = (CARD_SIZES.0..=CARD_SIZES.1).step_by(STEP as usize);
        let looks = CardLook::ALL.into_iter().flat_map(|l| sizes.clone().map(move |n| (l, n)));
        looks.map(|(card_look, cards)| Look { cards, card_look, ..Look::default() }).collect()
    }

    /// The tracker at every size on a `w` × `h` client: at today's spot, and moved right of the
    /// cards and below them, each kept clear as the game loop does (`place::look_for`).
    fn tracker_looks(w: i32, h: i32) -> Vec<Look> {
        let sizes = (TRACKER_SIZES.0..=TRACKER_SIZES.1).step_by(STEP as usize);
        let spots = [None, Some([0.85, 0.2]), Some([0.45, 0.75])];
        let choices = sizes
            .flat_map(|n| spots.map(|at| Choice { tracker_size: n, tracker_at: at, ..Choice::default() }));
        choices.map(|c| place::look_for(w, h, &c)).collect()
    }

    /// The "Start" tracker with two starting sets: the better-winning row, then the popular one with
    /// four items and the widest ±; Weapon of Destiny's Start from an older list, its part alone with
    /// its label; and its Start with two items, from two parts and from one part both share.
    fn starts(c: Rect) -> [Overlay; 4] {
        let row = |ids: &[i64], lift, popular| PathRow {
            items: ids
                .iter()
                .map(|&id| RowItem { item: Item { id, name: String::new() }, owned: false })
                .collect(),
            lift: Some(lift),
            popular,
        };
        let mut two = start(c);
        let combo = two.combo.as_mut().unwrap();
        (combo.items, combo.counts) = (vec![], vec![]);
        combo.rows = vec![row(&[4629, 3118], 28, false), row(&[3089, 3089, 3157, 3135], -327, true)];
        let mut destiny = start(c);
        let combo = destiny.combo.as_mut().unwrap();
        (combo.items, combo.counts, combo.destiny) = (combo.items[..1].to_vec(), vec![], true);
        [two, destiny, destiny_leads(c, [0, 1]), destiny_leads(c, [0, 0])]
    }

    /// Weapon of Destiny's Start with its two items, long-named, each from the part `parts` names
    /// (two parts, or one both share), of the Start's first items.
    fn destiny_leads(c: Rect, parts: [usize; 2]) -> Overlay {
        let mut o = start(c);
        let combo = o.combo.as_mut().unwrap();
        let n = parts[1] + 1;
        let lead =
            |id, name: &str, part| Lead { item: Item { id, name: name.into() }, rate: Some(5310), part };
        (combo.items, combo.counts, combo.destiny) = (combo.items[..n].to_vec(), vec![1; n], true);
        combo.leads = vec![
            lead(3089, "Blade of The Ruined King", parts[0]),
            lead(3157, "Rabadon's Deathcap", parts[1]),
        ];
        o
    }

    /// Every tracker the tests draw: expanded at its largest, compact, with Destiny, the "Start"
    /// tracker (one set, two sets and Weapon of Destiny's) and both path-row trackers.
    fn trackers(c: Rect) -> Vec<Overlay> {
        let mut destiny = tracker(c, true);
        destiny.combo.as_mut().unwrap().destiny = true;
        let mut all = vec![tracker(c, true), tracker(c, false), destiny, start(c)];
        all.extend(starts(c));
        all.extend(with_rows(c));
        all
    }

    #[test]
    fn the_ink_holds_every_shape_the_painter_draws_at_every_look_size_and_spot() {
        let mut paints = Paints::new();
        for (w, h) in SCREENS.into_iter().chain([(1920, 1200), (1440, 1080)]) {
            // Off the main monitor's corner, so the rects come out in screen pixels.
            let c = Rect { x: -w, y: 40, w, h };
            let mut overlays = Vec::new();
            for look in card_looks() {
                overlays.extend([Layout::Three, Layout::Four].map(|l| Overlay { look, ..with_cards(c, l) }));
            }
            for look in tracker_looks(w, h) {
                overlays.extend(trackers(c).into_iter().map(|o| Overlay { look, ..o }));
            }
            for o in overlays {
                let ink = of(&o);
                assert!(!ink.is_empty());
                let shapes = paints.of(&Overlay { client: client(w, h), ..o.clone() });
                assert!(shapes.len() > 10, "{w}x{h}: the painter drew {}", shapes.len());
                for r in shapes {
                    assert!(inside(r, &ink, (c.x, c.y)), "{w}x{h} {:?}: {r:?} outside {ink:?}", o.look);
                }
            }
        }
    }

    /// `of` as it was before the sizes and looks came, to pin today's rects to the pixel.
    fn today_of(overlay: &Overlay) -> Vec<Rect> {
        let Overlay { client, cards, row, under, combo, bench, look: _, pick: _ } = overlay;
        let s = Scale::new(client.h, 1.0);
        let screen = |r: egui::Rect| {
            let r = r.expand(s.len(16.0));
            let (x0, y0) = (r.min.x.floor() as i32, r.min.y.floor() as i32);
            let (x1, y1) = (r.max.x.ceil() as i32, r.max.y.ceil() as i32);
            Rect { x: client.x + x0, y: client.y + y0, w: x1 - x0, h: y1 - y0 }
        };
        let mut ink = Vec::new();
        for card in cards {
            let m = place::card(card.frame, s);
            let grade = egui::Rect::from_center_size(m.grade, vec2(s.len(GRADE_CELL.x), s.len(GRADE_CELL.y)));
            let stroke = egui::Rect::from_min_size(m.stroke, vec2(s.len(STROKE_BOX.x), s.len(STROKE_BOX.y)));
            let rate = egui::Rect::from_min_size(m.rate, vec2(s.len(RATE_WIDTH), s.len(RATE_SIZE)));
            ink.push(screen(m.scrim.union(grade).union(stroke).union(rate).union(m.note)));
        }
        if let Some(row) = row
            && !cards.is_empty()
            && !under.is_empty()
        {
            let u = place::lines(*row, under.len(), s);
            let text = u.rows.iter().fold(u.shade, |all, (top, height)| {
                all.union(egui::Rect::from_min_size(
                    pos2(u.center - u.width / 2.0, *top),
                    vec2(u.width, *height),
                ))
            });
            ink.push(screen(text));
        }
        if let (true, Some(tracker)) = (cards.is_empty(), combo) {
            ink.push(screen(place::combo_bounds(tracker, s)));
        }
        for label in bench {
            let Label { slot, rate: _ } = label;
            ink.push(screen(place::bench(*slot, s).line));
        }
        ink
    }

    #[test]
    fn at_today_s_look_the_ink_is_today_s_to_the_pixel() {
        for (w, h) in SCREENS.into_iter().chain([(1920, 1200), (1440, 1080), (1280, 720)]) {
            let c = Rect { x: 7, y: 3, w, h };
            let mut all: Vec<Overlay> = [Layout::Three, Layout::Four].map(|l| with_cards(c, l)).into();
            all.extend(trackers(c));
            all.push(benched(c));
            for o in all {
                assert_eq!(o.look, Look::default());
                assert_eq!(of(&o), today_of(&o), "{w}x{h}");
            }
        }
    }

    #[test]
    fn the_bench_labels_keep_their_ink_at_any_look() {
        // The bench's win rates aren't card notes: no look or size moves their ink.
        let look =
            Look { cards: 65, card_look: CardLook::Minimal, tracker: 145, tracker_at: Some((37, 300)) };
        for (w, h) in [(1024, 576), (1920, 1080), (2560, 1440)] {
            let o = benched(client(w, h));
            assert_eq!(of(&Overlay { look, ..o.clone() }), of(&o), "{w}x{h}");
        }
    }

    #[test]
    fn the_tracker_s_ink_is_place_s_mask_and_the_clamp_s_mask_holds_it() {
        for (w, h) in SCREENS.into_iter().chain([(1920, 1200), (1440, 1080)]) {
            let c = client(w, h);
            for look in tracker_looks(w, h) {
                let s = Scale::new(h, 1.0).sized(look.tracker);
                let largest = place::mask_rect(place::largest(s, look.tracker_at).1, s, c);
                for o in trackers(c) {
                    let o = Overlay { look, ..o };
                    let bounds = place::combo_bounds_at(o.combo.as_ref().unwrap(), s, look.tracker_at);
                    let ink = of(&o);
                    assert_eq!(ink, vec![place::mask_rect(bounds, s, c)], "{w}x{h} {look:?}");
                    let r = ink[0];
                    let within = largest.x <= r.x
                        && largest.y <= r.y
                        && r.x + r.w <= largest.x + largest.w
                        && r.y + r.h <= largest.y + largest.h;
                    assert!(within, "{w}x{h} {look:?}: {r:?} outside the clamp's {largest:?}");
                }
            }
        }
    }

    #[test]
    fn the_overlay_window_holds_the_expanded_tracker_with_path_rows_at_every_size() {
        for (w, h) in SCREENS {
            // The window covers League's client area, as the overlay's `client`.
            let c = client(w, h);
            for o in [tracker(c, true)].into_iter().chain(with_rows(c)) {
                for r in painted(&o) {
                    // The shade runs off the left edge on purpose: Windows cuts it there.
                    assert!(r.min.y >= 0.0 && r.max.x <= w as f32 && r.max.y <= h as f32, "{w}x{h}: {r:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_to_draw_has_no_ink() {
        assert!(of(&Overlay::default()).is_empty());
        assert!(of(&Overlay { client: client(1920, 1080), ..Overlay::default() }).is_empty());
    }

    #[test]
    fn the_pick_block_s_mask_is_blanked_as_it_is() {
        // A game window away from the screen's corner: the mask is in its client pixels.
        let c = Rect { x: 448, y: 232, w: 1920, h: 1080 };
        let mask = Rect { x: -12, y: 380, w: 387, h: 347 };
        let at = PickAt { left: 34.0, top: 480.0, col: 300.0, mask };
        let pick = PickBlock {
            at,
            combo: None,
            count: None,
            plan: None,
            maxed: None,
            cooldowns: vec![],
            fresh: true,
            why: None,
        };
        let cards = Overlay { under: vec![], ..with_cards(c, Layout::Three) };
        let ink = of(&Overlay { pick: Some(pick), ..cards.clone() });
        assert!(ink.contains(&Rect { x: c.x - 12, y: c.y + 380, ..mask }), "{ink:?}");
        assert_eq!(ink.len(), of(&cards).len() + 1, "one rect more, the mask's");
    }

    #[test]
    fn the_marks_stay_below_the_title_band_and_the_card_lines_above_the_cards() {
        for (w, h) in SCREENS.into_iter().chain([(1920, 1200), (1440, 1080)]) {
            let cap = capture_rect(client(w, h));
            let (top, rows) = band_rows(cap.h as u32);
            for (layout, look) in [Layout::Three, Layout::Four]
                .into_iter()
                .flat_map(|l| card_looks().into_iter().map(move |k| (l, k)))
            {
                let o = Overlay { look, ..with_cards(client(w, h), layout) };
                let ink = in_capture(&of(&o), cap);
                assert_eq!(ink.len(), layout.cards() + 1, "{w}x{h}: a strip per card and the card lines");
                let (lines, strips) = ink.split_last().unwrap();
                for r in strips {
                    assert!(
                        r.y >= (top + rows) as i32,
                        "{w}x{h} {layout:?}: {r:?} reaches the band (rows {top}+{rows})"
                    );
                }
                assert!(
                    lines.y + lines.h <= top as i32,
                    "{w}x{h} {layout:?}: the card lines {lines:?} reach the band (rows {top}+{rows})"
                );
                // Above every row the pixel check reads too: it would see black where the lines were.
                let screen = of(&o)[layout.cards()];
                let first = (RIM_ROWS[0] * h as f32).floor() as i32;
                assert!(screen.y + screen.h <= first, "{w}x{h} {layout:?}: {screen:?} over row {first}");
            }
        }
    }

    #[test]
    fn the_tracker_and_the_pick_block_reach_into_the_title_band_at_the_left_on_16_9_and_21_9() {
        // Why the tracker is blanked: its lines sit level with the card titles, and over the left
        // card of a Maestro screen on a 16:9 one. Compact too: it shows all fight long.
        for (w, h) in [(1920, 1080), (2560, 1080)] {
            for expanded in [true, false] {
                let cap = capture_rect(client(w, h));
                let (top, rows) = band_rows(cap.h as u32);
                let ink = in_capture(&of(&tracker(client(w, h), expanded)), cap);
                assert_eq!(ink.len(), 1);
                let r = ink[0];
                assert!(r.x == 0 && r.w > 0, "{w}x{h}: from the capture's left edge: {r:?}");
                assert!(r.y < (top + rows) as i32 && r.y + r.h > top as i32, "{w}x{h}: {r:?}");
            }
            // At a pick the block's mask stands there: level with the three titles' band too, from
            // the capture's edge, and never on a card.
            let cap = capture_rect(client(w, h));
            let (top, rows) = band_rows(cap.h as u32);
            let o = pick_overlay(client(w, h), Layout::Three, &Block::Empty).unwrap();
            let mask = in_capture(&of(&o), cap).pop().unwrap();
            assert!(mask.x == 0 && mask.w > 0, "{w}x{h}: from the capture's left edge: {mask:?}");
            assert!(mask.y < (top + rows) as i32 && mask.y + mask.h > top as i32, "{w}x{h}: {mask:?}");
        }
        let maestro_left = card_frames(client(1920, 1080), Layout::Four)[0];
        let compact = of(&tracker(client(1920, 1080), false))[0];
        assert!(compact.x + compact.w > maestro_left.x, "{compact:?} over {maestro_left:?}");
        // So a Maestro screen on 16:9 has no block: the lines go above its cards, and nothing is
        // blanked over its left card.
        assert_eq!(pick_overlay(client(1920, 1080), Layout::Four, &Block::Empty), None);
    }

    #[test]
    fn the_tracker_is_blanked_whole_without_cards_and_with_them_only_the_pick_block_s_mask_is() {
        let c = client(1920, 1080);
        for expanded in [true, false] {
            let o = tracker(c, expanded);
            let bounds = place::combo_bounds(o.combo.as_ref().unwrap(), Scale::new(c.h, 1.0));
            assert_eq!(
                of(&o),
                vec![place::mask_rect(bounds, Scale::new(c.h, 1.0), c)],
                "the ink and the shade, grown"
            );
            // The painter draws no tracker of its own with the cards, so neither does the ink: the
            // cards' strips alone, or one rect more, the pick block's mask, where it's drawn.
            for layout in [Layout::Three, Layout::Four] {
                let cards = with_cards(c, layout);
                let with = Overlay { combo: o.combo.clone(), ..cards.clone() };
                assert_eq!(of(&with), of(&cards), "{layout:?}");
                let Some(pick) = pick_overlay(c, layout, &Block::Full) else { continue };
                let both = Overlay { combo: o.combo.clone(), ..pick.clone() };
                assert_eq!(
                    of(&both),
                    of(&pick),
                    "{layout:?}: the tracker's own bounds aren't blanked beside the block"
                );
                // The lines above the cards go; the block's mask is the one rect in their place.
                let mut want = of(&cards);
                want.pop();
                want.push(pick.pick.as_ref().unwrap().at.mask);
                assert_eq!(of(&pick), want, "{layout:?}: a strip a card, then the block's mask as it is");
            }
        }
    }

    /// What a pick block holds, to paint it at its fullest and at its emptiest.
    #[derive(Clone, Copy, Debug)]
    enum Block {
        /// A ✦ chain of five, two in: the goal with its cooldowns and hold, four icons, a long plan
        /// and a long why.
        Full,
        /// A chain of six: its count in words after the title.
        Over5,
        /// A chain of thirteen, one in, with no play line: its twelve picks left fill every needs
        /// row (`NEEDS_ROWS`, the last ending in "…"), then its cooldowns, the hold, four icons and
        /// a long why.
        Chain,
        /// The tracker alone, on a build kept from earlier: nothing under it.
        Kept,
        /// The tracker and its plan, no why.
        Plan,
        /// A why for another style, nothing else.
        Why,
        /// No style, no why: nothing to draw, its mask all the same.
        Empty,
    }

    const PLAY: &str =
        "Alternate your two loop spells; keep the others ready so every refund lands on the loop.";
    const WHY: &str = "Recursion and Shrink Engine both cut every cooldown, so the loop spells come back \
                       before the fight ends.";
    /// The `Chain` block's picks left: each fits a row of its own at every client (a longer one
    /// would be cut and end the list), and together they run past the last row.
    const CHAIN: [&str; 12] = [
        "Goliath",
        "Tank Engine",
        "Upgrade Immolate",
        "Shield Bash",
        "Mystic Punch",
        "Giant Slayer",
        "Magic Missile",
        "Symphony of War",
        "Blade Waltz",
        "Draw Your Sword",
        "Sneakerhead",
        "Recursion",
    ];

    /// Three or four cards on `c` and, beside them, `block`: as the game loop builds it, the cards'
    /// marks and the block's `at` from `place::pick_fits`, nothing above the cards. `None` where the
    /// block doesn't fit beside the cards (the lines go above them).
    fn pick_overlay(c: Rect, layout: Layout, block: &Block) -> Option<Overlay> {
        pick_overlay_at(c, layout, block, Look::default())
    }

    /// The same drawn as `look` says (a moved tracker).
    fn pick_overlay_at(c: Rect, layout: Layout, block: &Block, look: Look) -> Option<Overlay> {
        let zero = Rect { x: 0, y: 0, ..c };
        let at = place::pick_fits(zero, layout, &look, Scale::new(c.h, 1.0))?;
        // The fixture's long title runs past the column; the short one leaves its marks room.
        let long = tracker(c, false).combo;
        let combo = long.clone().map(|t| Combo { title: "Big Archmage".into(), ..t });
        let named = Some(PickWhy { named: Some("Spark Veigar".into()), text: WHY.into() });
        let empty = PickBlock {
            at,
            combo: None,
            count: None,
            plan: None,
            maxed: None,
            cooldowns: vec![],
            fresh: true,
            why: None,
        };
        let pick = match block {
            // The largest: the long title and five marks, three cooldowns, four plan rows, four why rows.
            Block::Full => PickBlock {
                combo: long.map(|t| Combo { destiny: true, ..t }),
                count: Some(ChainCount { picked: 2, full: 5 }),
                plan: Some(format!("{PLAY} {PLAY} {PLAY}")),
                maxed: Some("(510 maxed)".into()),
                cooldowns: vec!["E 4.9 s".into(), "Q 5.4 s".into(), "W 7.6 s".into()],
                why: Some(PickWhy {
                    named: Some("Courage of the Colossus chain".into()),
                    text: format!("{WHY} {WHY}"),
                }),
                ..empty
            },
            Block::Over5 => PickBlock {
                combo,
                count: Some(ChainCount { picked: 2, full: 6 }),
                plan: Some(PLAY.into()),
                ..empty
            },
            Block::Chain => PickBlock {
                combo: long.map(|t| Combo {
                    track: Some(Track::Needs {
                        picks: CHAIN.map(String::from).to_vec(),
                        progress: Progress::Far,
                    }),
                    ..t
                }),
                count: Some(ChainCount { picked: 1, full: 13 }),
                cooldowns: vec!["E 4.9 s".into(), "Q 5.4 s".into(), "W 7.6 s".into()],
                why: Some(PickWhy {
                    named: Some("Courage of the Colossus chain".into()),
                    text: format!("{WHY} {WHY}"),
                }),
                ..empty
            },
            Block::Kept => {
                PickBlock { combo, count: Some(ChainCount { picked: 1, full: 3 }), fresh: false, ..empty }
            }
            Block::Plan => PickBlock {
                combo,
                count: Some(ChainCount { picked: 3, full: 3 }),
                plan: Some(PLAY.into()),
                cooldowns: vec!["Q 5.4 s".into()],
                ..empty
            },
            Block::Why => PickBlock { why: named, ..empty },
            Block::Empty => empty,
        };
        let cards = with_cards(c, layout);
        Some(Overlay { under: vec![], look, pick: Some(pick), ..cards })
    }

    const BLOCKS: [Block; 7] =
        [Block::Full, Block::Over5, Block::Chain, Block::Kept, Block::Plan, Block::Why, Block::Empty];

    /// Every client shape the tests judge a block on: 576p and 720p, 1080p and 1440p, 16:10 at three
    /// sizes, 4:3, 5:4 and 3:2, 21:9, and the two room-bound sizes (1366x768, 1600x900).
    const CLIENTS: [(i32, i32); 15] = [
        (1366, 768),
        (1600, 900),
        (1500, 1000),
        (1024, 576),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (1024, 640),
        (1280, 800),
        (1920, 1200),
        (1440, 1080),
        (1024, 768),
        (1280, 1024),
        (2560, 1080),
    ];

    /// What points times pixels per point may be off by: the largest block's shade is the mask less its
    /// margin to the pixel, so the widest painted shade meets it at the float's last digits.
    const FLOAT_SLACK: f32 = 0.01;

    /// How far inside the block's mask the painter's shapes (and `MARGIN` round each) lie, in
    /// client pixels: the least gap over every shape and side; negative where one pokes out.
    fn gap_inside(mask: Rect, shapes: &[egui::Rect], grow: f32) -> f32 {
        let (x0, y0) = (mask.x as f32, mask.y as f32);
        let (x1, y1) = ((mask.x + mask.w) as f32, (mask.y + mask.h) as f32);
        let gaps = shapes.iter().flat_map(|r| {
            let r = r.expand(grow);
            [r.min.x - x0, r.min.y - y0, x1 - r.max.x, y1 - r.max.y]
        });
        gaps.fold(f32::INFINITY, f32::min)
    }

    /// How far inside `mask` the shapes' bounds stay at the bottom and the right, as drawn.
    fn edge_gaps(mask: Rect, shapes: &[egui::Rect]) -> (f32, f32) {
        let all = shapes.iter().fold(shapes[0], |all, r| all.union(*r));
        (((mask.y + mask.h) as f32) - all.max.y, ((mask.x + mask.w) as f32) - all.max.x)
    }

    #[test]
    fn the_painted_block_and_its_shade_grown_by_the_margin_lie_inside_the_mask() {
        let mut paints = Paints::new();
        let (mut worst, mut bare, mut fit, mut none) = (f32::INFINITY, f32::INFINITY, 0, 0);
        // How near the largest block's ink comes to the mask's bottom and right, past the margin.
        let (mut bottom, mut right) = (f32::INFINITY, f32::INFINITY);
        // Every client at today's spot, and at 1080p the spots moved right, where the block's shade
        // grows toward card 3 (L 1615 on the tracker's column, L 1621 on 265 px), and down to
        // rule 3's limit (T 796).
        let moved = [(1615, 400), (1621, 400), (34, 796)]
            .map(|at| (1920, 1080, Look { tracker_at: Some(at), ..Look::default() }));
        for (w, h, look) in CLIENTS.map(|(w, h)| (w, h, Look::default())).into_iter().chain(moved) {
            let c = Rect { x: 300, y: 40, w, h };
            let grow = Scale::new(h, 1.0).fixed(place::MARGIN);
            for layout in [Layout::Three, Layout::Four] {
                for block in BLOCKS {
                    let o = pick_overlay_at(c, layout, &block, look);
                    let moved = look.tracker_at.is_some() && layout == Layout::Three;
                    assert!(o.is_some() || !moved, "{look:?}: the moved spot fits");
                    let Some(o) = o else {
                        none += 1;
                        continue;
                    };
                    fit += 1;
                    let mask = o.pick.as_ref().unwrap().at.mask;
                    // The block alone: no card's marks among the shapes.
                    let alone = Overlay { cards: vec![], row: None, client: client(w, h), ..o.clone() };
                    for ppp in [1.0, 1.5, 2.0] {
                        let shapes = paints.at(&alone, ppp);
                        let drawn = !matches!(block, Block::Empty);
                        assert_eq!(
                            !shapes.is_empty(),
                            drawn,
                            "{w}x{h} {layout:?} {block:?} @{ppp}: {shapes:?}"
                        );
                        let gap = gap_inside(mask, &shapes, grow);
                        worst = worst.min(gap);
                        bare = bare.min(gap_inside(mask, &shapes, 0.0));
                        if matches!(block, Block::Full) {
                            let (b, r) = edge_gaps(mask, &shapes);
                            (bottom, right) = (bottom.min(b - grow), right.min(r - grow));
                        }
                        assert!(
                            gap >= -FLOAT_SLACK,
                            "{w}x{h} {layout:?} {block:?} @{ppp}: a shape grown by {grow} pokes {gap} out of {mask:?}"
                        );
                        // The mask is what `ink::of` blanks, moved onto the screen.
                        assert!(of(&o).contains(&Rect { x: c.x + mask.x, y: c.y + mask.y, ..mask }));
                        if matches!(block, Block::Chain) {
                            // Its needs wrap: with one short pick the why stands higher.
                            let mut short = alone.clone();
                            let combo = short.pick.as_mut().unwrap().combo.as_mut().unwrap();
                            combo.track =
                                Some(Track::Needs { picks: vec!["Goliath".into()], progress: Progress::Far });
                            let low = |s: &[egui::Rect]| s.iter().map(|r| r.max.y).fold(f32::MIN, f32::max);
                            let one_row = paints.at(&short, ppp);
                            assert!(
                                low(&shapes) > low(&one_row),
                                "{w}x{h} {layout:?} @{ppp}: the needs don't wrap"
                            );
                            // And its rows are full: twice the picks take no more room.
                            let combo = short.pick.as_mut().unwrap().combo.as_mut().unwrap();
                            let twice = [CHAIN, CHAIN].concat().into_iter().map(String::from).collect();
                            combo.track = Some(Track::Needs { picks: twice, progress: Progress::Far });
                            let full = paints.at(&short, ppp);
                            assert_eq!(
                                low(&full),
                                low(&shapes),
                                "{w}x{h} {layout:?} @{ppp}: room for more picks"
                            );
                        }
                    }
                }
            }
        }
        assert!(fit >= 40 && none >= 10, "{fit} blocks fit, {none} fell back");
        // The largest block reaches both edges: the bottom with its last why row, the right with a
        // full-width head, each within a pixel of the mask's margin.
        assert!(bottom <= 1.0, "the largest block stops {bottom} px short of the mask's bottom margin");
        assert!(right <= 1.0, "the largest block stops {right} px short of the mask's right margin");
        eprintln!(
            "parity: {fit} blocks at ppp 1, 1.5 and 2, worst gap {worst} px grown by the margin, \
             {bare} px as drawn; the largest comes within {bottom} px (bottom) and {right} px (right) \
             of the margin; {none} fell back"
        );
    }

    #[test]
    fn the_block_s_mask_touches_no_card_on_any_layout_and_the_lines_fall_back_where_it_would() {
        for (w, h) in CLIENTS {
            let c = Rect { x: -w, y: 40, w, h };
            let zero = client(w, h);
            for layout in [Layout::Three, Layout::Four] {
                let cards = || click_areas(zero, layout).into_iter().chain(card_frames(zero, layout));
                // 4:3 and 5:4 have no room beside the cards, nor does a Maestro screen at 16:9 or 16:10.
                let lines = [(1440, 1080), (1024, 768), (1280, 1024), (1500, 1000)].contains(&(w, h))
                    || (layout == Layout::Four
                        && [16.0 / 9.0, 1.6].iter().any(|r| (w as f32 / h as f32 - r).abs() < 0.01));
                for block in BLOCKS {
                    let o = pick_overlay(c, layout, &block);
                    assert_eq!(o.is_none(), lines, "{w}x{h} {layout:?} {block:?}: the block or the lines");
                    let Some(o) = o else { continue };
                    let mask = of(&o)[o.cards.len()];
                    for card in cards() {
                        let apart = mask.x + mask.w < c.x + card.x
                            || c.x + card.x + card.w < mask.x
                            || mask.y + mask.h < c.y + card.y
                            || c.y + card.y + card.h < mask.y;
                        assert!(apart, "{w}x{h} {layout:?} {block:?}: {mask:?} touches the card {card:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_tracker_moved_right_keeps_the_block_s_mask_off_the_cards_by_rule_two() {
        // At 1080p a column at (1615, 400) clears the cards by rule 1, but the shade the block grows
        // to the left reaches card 3 unless the mask is judged too.
        let c = client(1920, 1080);
        let choice = Choice { tracker_at: Some([1615.0 / 1920.0, 400.0 / 1080.0]), ..Choice::default() };
        let look = place::look_for(1920, 1080, &choice);
        let o = pick_overlay_at(c, Layout::Three, &Block::Full, look).expect("fits at L 1615 with col = tc");
        let mask = o.pick.as_ref().unwrap().at.mask;
        for card in click_areas(c, Layout::Three) {
            let apart = mask.x + mask.w < card.x
                || card.x + card.w < mask.x
                || mask.y + mask.h < card.y
                || card.y + card.h < mask.y;
            assert!(apart, "{look:?}: {mask:?} touches the card {card:?}");
        }
    }

    #[test]
    fn an_empty_block_is_blanked_all_the_same_and_the_mask_is_the_same_whatever_it_holds() {
        for (w, h) in [(1024, 576), (1920, 1080), (1920, 1200)] {
            let c = client(w, h);
            let empty = pick_overlay(c, Layout::Three, &Block::Empty).unwrap();
            let pick = empty.pick.as_ref().unwrap();
            assert_eq!((&pick.combo, &pick.plan, &pick.why), (&None, &None, &None));
            let ink = of(&empty);
            assert!(ink.contains(&pick.at.mask), "{w}x{h}: the empty block's mask is blanked: {ink:?}");
            // Fixed for the whole pick: a style or a why arriving moves nothing.
            for block in BLOCKS {
                let o = pick_overlay(c, Layout::Three, &block).unwrap();
                assert_eq!(of(&o), ink, "{w}x{h} {block:?}");
            }
        }
    }

    #[test]
    fn rects_go_into_the_capture_s_pixels_cut_to_it() {
        let cap = Rect { x: 100, y: 50, w: 200, h: 100 };
        let rects = [
            Rect { x: 110, y: 60, w: 20, h: 10 },
            Rect { x: 50, y: 40, w: 100, h: 30 },
            Rect { x: 290, y: 140, w: 50, h: 50 },
            Rect { x: 400, y: 60, w: 10, h: 10 },
            Rect { x: 110, y: 60, w: 0, h: 10 },
        ];
        assert_eq!(
            in_capture(&rects, cap),
            vec![
                Rect { x: 10, y: 10, w: 20, h: 10 },
                Rect { x: 0, y: 0, w: 50, h: 20 },
                Rect { x: 190, y: 90, w: 10, h: 10 },
            ]
        );
    }

    #[test]
    fn blanking_blacks_out_only_the_rects() {
        let (w, h) = (6u32, 4u32);
        let mut bgra = vec![200u8; (w * h * 4) as usize];
        blank(
            &mut bgra,
            w,
            &[
                Rect { x: 1, y: 1, w: 2, h: 2 },
                Rect { x: 5, y: 3, w: 4, h: 4 },
                Rect { x: 4, y: 0, w: -3, h: -2 },
            ],
        );
        let px = |x: u32, y: u32| &bgra[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        for (x, y) in [(1, 1), (2, 1), (1, 2), (2, 2), (5, 3)] {
            assert_eq!(px(x, y), [0, 0, 0, 255], "{x},{y}");
        }
        for (x, y) in [(0, 0), (3, 1), (1, 3), (4, 3), (5, 2)] {
            assert_eq!(px(x, y), [200, 200, 200, 200], "{x},{y}");
        }
    }

    #[test]
    fn the_old_ink_stays_blanked_for_a_second_after_a_change() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let c = client(1920, 1080);
        let (cards, combo) = (with_cards(c, Layout::Three), tracker(c, true));
        let mut ink = Ink::default();
        assert_eq!(ink.at(&combo, t0), of(&combo));
        assert_eq!(ink.at(&combo, ms(5_000)), of(&combo), "the same overlay carries nothing");
        // Respawned with nothing to track: the tracker's ink stays a second.
        let empty = Overlay { client: c, ..Overlay::default() };
        assert_eq!(ink.at(&empty, ms(6_000)), of(&combo));
        assert_eq!(ink.at(&empty, ms(6_999)), of(&combo));
        assert!(ink.at(&empty, ms(7_000)).is_empty());
        // Cards up, then gone: their marks stay a second.
        ink.at(&cards, ms(8_000));
        assert_eq!(ink.at(&empty, ms(9_000)), of(&cards));
        assert!(ink.at(&empty, ms(10_000)).is_empty());
        // A reroll: the old marks and the new.
        let mut rerolled = cards.clone();
        rerolled.cards[0].note = None;
        ink.at(&cards, ms(11_000));
        let both = ink.at(&rerolled, ms(11_200));
        assert_eq!(both, [of(&rerolled), of(&cards)].concat());
    }

    #[test]
    fn card_ink_counts_as_blanked_while_it_s_carried() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let c = client(1920, 1080);
        let (cards, combo) = (with_cards(c, Layout::Three), tracker(c, true));
        let empty = Overlay { client: c, ..Overlay::default() };
        let mut ink = Ink::default();
        ink.at(&combo, t0);
        assert!(!ink.cards_blanked(), "the tracker isn't card ink");
        ink.at(&cards, ms(100));
        assert!(ink.cards_blanked());
        ink.at(&empty, ms(200));
        assert!(ink.cards_blanked(), "the marks' ink is carried");
        ink.at(&empty, ms(1_199));
        assert!(ink.cards_blanked());
        ink.at(&empty, ms(1_200));
        assert!(!ink.cards_blanked(), "a second on");
    }

    #[test]
    fn ink_drawn_without_cards_is_dropped_once_the_cards_are_up() {
        // The cards win: the tracker goes as they come, and their titles must be read at once, also
        // the left Maestro card's under where the tracker was.
        let t0 = Instant::now();
        let c = client(1920, 1080);
        let (cards, combo) = (with_cards(c, Layout::Four), tracker(c, false));
        let mut ink = Ink::default();
        ink.at(&combo, t0);
        assert_eq!(ink.at(&cards, t0 + Duration::from_millis(200)), of(&cards));
    }
}
