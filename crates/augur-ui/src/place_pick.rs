//! Test only: the pick block's place (`pick_fits`, `pick_rows`, `pick_largest`) and the glance
//! floor (`Scale::glanced`).

use super::*;
use augur_core::combo::{Progress, Track};
use augur_core::geometry::Layout::{self, Four, Three};
use augur_core::overlay::Item;

/// Block (`pick_fits` is `Some`) or today's lines above the cards (`None`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    Block,
    Lines,
}
use Fit::{Block, Lines};

fn fit(p: Option<PickAt>) -> Fit {
    if p.is_some() { Block } else { Lines }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn client(w: i32, h: i32) -> geometry::Rect {
    geometry::Rect { x: 0, y: 0, w, h }
}

/// The look the game loop resolves on a `w` × `h` client for a tracker at `size` percent, at
/// today's spot.
fn look(w: i32, h: i32, size: u32) -> Look {
    look_for(w, h, &Choice { tracker_size: size, ..Choice::default() })
}

/// The look with the tracker's column at `at`, at 100 %.
fn moved(at: (i32, i32)) -> Look {
    Look { tracker_at: Some(at), ..Look::default() }
}

/// `pick_fits` as the game loop calls it: on the client's scale at 1 pixel per point.
fn fits(w: i32, h: i32, layout: Layout, look: &Look) -> Option<PickAt> {
    pick_fits(client(w, h), layout, look, Scale::new(h, 1.0))
}

/// `r` (points) in pixels at `ppp`.
fn pixels(r: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(r.min * ppp, r.max * ppp)
}

/// A whole pixel between the mask `m` and the card `c`, on one side at least.
fn a_pixel_off(m: geometry::Rect, c: geometry::Rect) -> bool {
    let (mx, my, mw, mh) = (i64::from(m.x), i64::from(m.y), i64::from(m.w), i64::from(m.h));
    let (cx, cy, cw, ch) = (i64::from(c.x), i64::from(c.y), i64::from(c.w), i64::from(c.h));
    mx + mw < cx || cx + cw < mx || my + mh < cy || cy + ch < my
}

fn item(id: i64) -> Item {
    Item { id, name: format!("item {id}") }
}

/// The Archmage loop at the pick (`Combo::at_pick`): a goal, a held rank, four items, compact.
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
        items: vec![item(4629), item(3118), item(4005), item(4628)],
        rows: vec![],
        expanded: false,
        destiny: false,
        counts: vec![],
    }
}

/// A chain at the pick: its picks left and three items, no hold.
fn chain() -> Combo {
    Combo {
        title: "Bruiser chain".into(),
        track: Some(Track::Needs {
            picks: vec!["Goliath".into(), "Tank Engine".into()],
            progress: Progress::Near,
        }),
        condition: None,
        items: vec![item(3078), item(6333), item(3053)],
        ..archmage()
    }
}

/// Every shape a tracker at the pick takes: a goal and a hold, a chain, a ✦ style with Destiny,
/// one with nothing to track, one with no items, and a title alone.
fn pick_combos() -> Vec<Combo> {
    let star = Combo { star: true, destiny: true, ..archmage() };
    let bare = Combo { track: None, condition: None, ..archmage() };
    let no_items = Combo { items: vec![], ..archmage() };
    let title = Combo { track: None, condition: None, items: vec![], ..archmage() };
    vec![archmage(), chain(), star, bare, no_items, title]
}

#[test]
fn glanced_type_keeps_to_twelve_pixels_and_its_row_ratio() {
    let s = Scale::new(1080, 1.0);
    let g = s.glanced();
    // At 1080p and 100 % no tracker type is under 12 px: the glance changes nothing there.
    for px in [TITLE, NUMBER, BODY, LABEL, PLAN_TYPE] {
        assert_eq!((g.text(px), g.row(17.0, px)), (s.text(px), s.row(17.0, px)), "{px}");
    }
    // At 75 % the body's 9.75 px is 10 unglanced and 12 glanced, on a 12 × 17 / 13 px row.
    assert_eq!(s.sized(75).text(BODY), 10.0);
    assert!(near(g.sized(75).text(BODY), 12.0), "{}", g.sized(75).text(BODY));
    assert!(near(g.sized(75).row(COMBO_LINE, BODY), 12.0 * 17.0 / 13.0));
    assert_eq!(g.sized(75).text(TITLE), 15.0, "15 px isn't floored");
    // 1024x576: the plan's 16 px is 8.53 unglanced, 12 glanced, on a 15.75 px row.
    let small = Scale::new(576, 1.0);
    assert!(near(small.text(PLAN_TYPE), 16.0 * 576.0 / 1080.0));
    assert!(near(small.glanced().text(PLAN_TYPE), 12.0), "{}", small.glanced().text(PLAN_TYPE));
    assert!(near(small.glanced().row(PLAN_ROW, PLAN_TYPE), 15.75));
    // Pixels, not points: at Windows' 150 % the 12 px are 8 points.
    assert!(near(Scale::new(576, 1.5).glanced().text(PLAN_TYPE), 8.0));
    // 4K: `TYPE_FLOOR` is 20 px there, more than 12, so the glance changes nothing.
    let big = Scale::new(2160, 1.0).sized(65);
    assert_eq!(big.glanced().text(14.0), big.text(14.0));
    // `sized` keeps it, it's off by default, and twice is once.
    assert_eq!(g.sized(120), Scale { part: 1.2, ..g });
    assert!(g.sized(120).glance && !Scale::new(576, 1.5).glance && g.glanced() == g);
    // No client: no NaN.
    assert!(Scale::new(0, 1.0).glanced().text(16.0).is_finite());
}

/// `Scale::text` and `Scale::row` as they were before the glance floor.
fn text_before(s: Scale, px: f32) -> f32 {
    if px * s.part < TYPE_FLOOR { s.fixed(TYPE_FLOOR) } else { s.len(px) }
}

fn row_before(s: Scale, row: f32, px: f32) -> f32 {
    if px * s.part < TYPE_FLOOR { s.fixed(TYPE_FLOOR * row / px) } else { s.len(row) }
}

/// Every unglanced place (`combo_at`, `largest`, `keep_clear`, the card marks and the lines) reads
/// type through `text` and `row`: unglanced, they're today's to the bit.
#[test]
fn the_unglanced_scale_floors_exactly_as_before() {
    let rows =
        [(COMBO_TITLE, TITLE), (COMBO_TRACK, NUMBER), (COMBO_LINE, BODY), (15.0, LABEL), (18.0, LABEL)];
    for h in [576, 720, 768, 900, 1080, 1200, 1440, 2160] {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            for size in (65..=145).step_by(5) {
                let s = Scale::new(h, ppp).sized(size);
                for (row, px) in rows.into_iter().chain([(PLAN_ROW, PLAN_TYPE), (NOTE_ROW, NOTE_TYPE)]) {
                    assert_eq!(s.text(px).to_bits(), text_before(s, px).to_bits(), "{h} @{ppp} {size} {px}");
                    assert_eq!(s.row(row, px).to_bits(), row_before(s, row, px).to_bits(), "{h} {size}");
                }
            }
        }
    }
}

#[test]
fn the_fight_keeps_its_own_largest_shape_and_spots() {
    // `LARGEST` is the fight's: expanded, a two-line tip, Destiny, `ITEMS` items or two path rows.
    let [items, paths] = &*LARGEST;
    assert!(items.expanded && items.tip.is_some() && items.destiny && items.star);
    assert_eq!((items.items.len(), paths.rows.len(), paths.rows[1].items.len()), (ITEMS, 2, ITEMS));
    // `largest` lays it out on the scale it's given, unglanced: at 576p the glance would grow it.
    for h in [576, 1080] {
        let s = Scale::new(h, 1.0);
        let [a, b] = LARGEST.each_ref().map(|c| combo_at(c, 2, s, Some((40, 300))));
        let (ink, bounds) = largest(s, Some((40, 300)));
        assert_eq!((ink, bounds), (a.ink.union(b.ink), a.ink.union(a.shade).union(b.ink).union(b.shade)));
    }
    let s = Scale::new(576, 1.0);
    assert!(largest(s.glanced(), None).0.height() > largest(s, None).0.height(), "the glance is the pick's");
    // The pick's largest is its own: the compact tracker at the pick, `ITEMS` items.
    assert!(!PICK_LARGEST.expanded && PICK_LARGEST.tip.is_none() && PICK_LARGEST.rows.is_empty());
    assert_eq!(PICK_LARGEST.items.len(), ITEMS);
    // `keep_clear` keeps the fight's tracker clear, not the pick block: T 824 below the cards is a
    // clear spot for the fight, where the block's rows would leave the client.
    assert_eq!(keep_clear(1920, 1080, 100, (900, 1080)), Clear { at: (900, 824), clear: true });
    assert_eq!(fits(1920, 1080, Three, &moved((900, 824))), None);
}

/// The fit at today's spot and size (`Look::default()`, what `look_for` gives for the default
/// choice on every screen), with three cards and with four, at 1, 1.25 and 1.5 pixels per point.
/// The outcomes:
///
/// | client | cards | outcome | why (client px; `u` = h / 1080) |
/// |---|---|---|---|
/// | 16:9 1024x576 … 3840x2160 | 3 | Block | 1080p: mask right 373.75 → 374, card 1 at 432; 576p: 219.55 → 220 vs 231 |
/// | 16:10 1024x640 … 3456x2160 | 3 | Block | room < tc so col = tc; 1920x1200: tracker gap 373 − 304.4 = 68.6 ≥ 54.4, mask right 344 vs 373 |
/// | 4:3, 5:4, 3:2 | 3 | Lines | rule 1: 1440x1080 card 1 at 192 < column 274 + 49 |
/// | 16:9, 16:10 | 4 | Lines | rule 1: 1080p card 1 at 248 < 274 + 49; 1920x1200 at 169 |
/// | 21:9, 32:9 | 3 and 4 | Block | 2560x1080 four cards: card 1 at 568, mask right 374; three: 752 |
///
/// At 21:9 and 32:9 the block sits far left of three cards: the plan's column ends at 334, card 1
/// is at 752 and 1,392 (418 and 1,058 px away).
#[test]
fn the_pick_block_fits_beside_the_cards_at_today_s_spot_and_size() {
    let wide = [
        (1024, 576),
        (1152, 648),
        (1280, 720),
        (1366, 768),
        (1600, 900),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
    ];
    let tall =
        [(1024, 640), (1280, 800), (1440, 900), (1680, 1050), (1920, 1200), (2560, 1600), (3456, 2160)];
    let square = [(1024, 768), (1280, 960), (1440, 1080), (1600, 1200), (2880, 2160)];
    let five_four = [(1280, 1024), (1350, 1080), (2700, 2160)];
    let three_two = [(1440, 960), (1620, 1080), (1920, 1280), (2160, 1440), (3240, 2160)];
    let ultra = [(2560, 1080), (3440, 1440), (5120, 2160), (3840, 1080), (5120, 1440), (7680, 2160)];
    let mut cases: Vec<(i32, i32, Layout, Fit)> = Vec::new();
    for (w, h) in wide.into_iter().chain(tall) {
        cases.extend([(w, h, Three, Block), (w, h, Four, Lines)]);
    }
    for (w, h) in square.into_iter().chain(five_four).chain(three_two) {
        cases.extend([(w, h, Three, Lines), (w, h, Four, Lines)]);
    }
    for (w, h) in ultra {
        cases.extend([(w, h, Three, Block), (w, h, Four, Block)]);
    }
    for (w, h, layout, want) in cases {
        assert_eq!(look(w, h, 100), Look::default(), "{w}x{h}: today's look");
        let px = fits(w, h, layout, &Look::default());
        assert_eq!(fit(px), want, "{w}x{h} {layout:?}");
        for ppp in [1.25, 1.5] {
            let at = pick_fits(client(w, h), layout, &Look::default(), Scale::new(h, ppp));
            assert_eq!(at, px, "{w}x{h} {layout:?} @{ppp}: the same, in client pixels");
        }
    }
}

#[test]
fn the_largest_block_s_mask_at_1080p_and_576p() {
    // 1080p: rows 360 to 647 (title 25, progress 20, cooldowns 17, 1 + hold 17, 7 + icons 28, 12 +
    // plan 84, 8 + why 68); the shade from 360 − 63 to 647 + 63, centre 34 + 300 × 77 / 240, half
    // width 300 × 182 / 240; grown by 16: -113.25 to 373.75 across, 281 to 726 down.
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let mask = geometry::Rect { x: -114, y: 281, w: 488, h: 445 };
    assert_eq!(at, PickAt { left: 34.0, top: 360.0, col: 300.0, mask });
    assert_eq!((mask.x + mask.w, mask.y + mask.h), (374, 726));
    // 576p: u = 0.533, the glance floor 12 px; rows from 192: title 15, progress 15, cooldowns 15.69,
    // 0.53 + hold 15.69, 3.73 + icons 14.93, 6.4 + plan 63, 4.27 + why 62.77, to 409.02; the shade
    // to 409.02 + 33.6, grown by 8.53: bottom 451.15. The column: 300 u × 12 / 8.53 = 225, room
    // 231 − 34.13 − 18.13 = 178.73; the mask's right 18.13 + 178.73 × 259 / 240 + 8.53 = 219.55.
    let small = fits(1024, 576, Three, &Look::default()).expect("fits");
    assert!(near(small.left, 34.0 * 576.0 / 1080.0) && near(small.top, 192.0), "{small:?}");
    assert!(near(small.col, 231.0 - 64.0 * 576.0 / 1080.0 - 34.0 * 576.0 / 1080.0), "{small:?}");
    assert_eq!(small.mask, geometry::Rect { x: -69, y: 149, w: 289, h: 303 });
    assert_eq!((small.mask.x + small.mask.w, small.mask.y + small.mask.h), (220, 452));
    // 1920x1200: the column's gap to card 1 is 373 − (37.78 + 266.67) = 68.56 against 49 u = 54.44;
    // room 373 − 71.11 − 37.78 = 264.11 is under the tracker's 266.67, so the plan's column is the
    // tracker's and keeps only its gap; the mask ends at 343.33 → 344, 29 px from the card.
    let tall = fits(1920, 1200, Three, &Look::default()).expect("fits");
    let u = 1200.0 / 1080.0;
    assert!(near(tall.col, 240.0 * u) && near(373.0 - tall.left - tall.col, 68.56), "{tall:?}");
    assert_eq!(tall.mask.x + tall.mask.w, 344);
}

#[test]
fn at_1080p_the_block_fits_up_to_a_140_percent_tracker_and_on_16_10_falls_back_at_110() {
    for size in (75..=145).step_by(5) {
        let l = look(1920, 1080, size);
        assert_eq!(fit(fits(1920, 1080, Three, &l)), if size <= 140 { Block } else { Lines }, "{size} %");
    }
    // 145 %: drawn at (37, 360), its 348 px column ends 47 px from card 1, under 49.
    let l = look(1920, 1080, 145);
    assert_eq!((l.tracker, l.tracker_at), (145, Some((37, 360))));
    // 140 %: 432 − (36 + 336) = 60; room 432 − 64 − 36 = 332 is under 336, so the plan's column is
    // the tracker's.
    let at = fits(1920, 1080, Three, &look(1920, 1080, 140)).expect("fits");
    assert_eq!((at.left, at.col), (36.0, 336.0));
    // 1920x1200 at 110 %: drawn at (37, 400), 373 − (37 + 293.33) = 42.67 < 54.44.
    let l = look(1920, 1200, 110);
    assert_eq!((l.tracker, l.tracker_at), (110, Some((37, 400))));
    assert_eq!(fits(1920, 1200, Three, &l), None);
}

/// The tracker's size on every screen, at the spot `look_for` resolves from today's (`u` = h / 1080;
/// the spots are worked out for three cards):
///
/// | screens | cards | fits at | the rest |
/// |---|---|---|---|
/// | 16:9, 1024x576 … 3840x2160 | 3 | 75–140 % | 145 %: rule 1, 1080p 432 − (37 + 348) = 47 < 49; 576p 231 − (20 + 185.6) = 25.4 < 26.1 |
/// | 16:9 | 4 | none | rule 1: card 1 under the column (1080p at 248) |
/// | 16:10, 1024x640 … 3456x2160 | 3 | 75–105 % | 110 %: rule 1, 1920x1200 above; 1024x640 199 − (19 + 156.4) = 23.6 < 29 |
/// | 16:10 | 4 | none | rule 1 |
/// | 4:3 1280x960 … 2880x2160, 5:4 | 3, 4 | 75–95 % | under 100 % the look moves the tracker below the cards (1440x1080: (34, 772) at 75 %, (34, 784) at 95 %, ink to 1009.9 and 1061.7); 100 %: today's spot, rule 1 (card 1 at 192); 105 % on: below at T 791, ink to 1097.4 > 1080, rule 3 |
/// | 4:3 1024x768 | 3, 4 | none | below the cards at (24, 549) the floored rows' ink reaches 769.6 > 768, rule 3 |
/// | 3:2 1440x960 … 3240x2160 | 3 | 75, 80, 95 % | 1620x1080: 75 and 80 % on the left (282 − (34 + 180) = 68, 282 − (34 + 192) = 56); 85, 90 %: rule 1 (44, 35); 95 %: below at (34, 784); 100 %: rule 1; 105 % on: rule 3 |
/// | 3:2 | 4 | 95 % | the left spots are three cards' (card 1 at 98 with four); 95 % is below the cards |
/// | 21:9, 32:9 | 3, 4 | 75–145 % | 2560x1080 at 145 % with four: card 1 at 568, the mask to 522.4 |
#[test]
fn the_tracker_s_size_decides_the_fit_on_every_screen() {
    let wide = [
        (1024, 576),
        (1152, 648),
        (1280, 720),
        (1366, 768),
        (1600, 900),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
    ];
    let tall =
        [(1024, 640), (1280, 800), (1440, 900), (1680, 1050), (1920, 1200), (2560, 1600), (3456, 2160)];
    let square =
        [(1280, 960), (1440, 1080), (1600, 1200), (2880, 2160), (1280, 1024), (1350, 1080), (2700, 2160)];
    let three_two = [(1440, 960), (1620, 1080), (1920, 1280), (2160, 1440), (3240, 2160)];
    let ultra = [(2560, 1080), (3440, 1440), (5120, 2160), (3840, 1080), (5120, 1440), (7680, 2160)];
    // The sizes that fit, from 75 % up to `top` in 5 % steps.
    let up_to = |top: u32| (75..=top).step_by(5).collect::<Vec<u32>>();
    let mut cases: Vec<((i32, i32), Layout, Vec<u32>)> = Vec::new();
    for screen in wide {
        cases.extend([(screen, Three, up_to(140)), (screen, Four, vec![])]);
    }
    for screen in tall {
        cases.extend([(screen, Three, up_to(105)), (screen, Four, vec![])]);
    }
    for screen in square {
        cases.extend([(screen, Three, up_to(95)), (screen, Four, up_to(95))]);
    }
    cases.extend([((1024, 768), Three, vec![]), ((1024, 768), Four, vec![])]);
    for screen in three_two {
        cases.extend([(screen, Three, vec![75, 80, 95]), (screen, Four, vec![95])]);
    }
    for screen in ultra {
        cases.extend([(screen, Three, up_to(145)), (screen, Four, up_to(145))]);
    }
    for ((w, h), layout, fit_at) in cases {
        for size in (75..=145).step_by(5) {
            let want = if fit_at.contains(&size) { Block } else { Lines };
            assert_eq!(fit(fits(w, h, layout, &look(w, h, size))), want, "{w}x{h} {layout:?} at {size} %");
        }
    }
    // The spots the table names.
    assert_eq!(look(1440, 1080, 75).tracker_at, Some((34, 772)));
    assert_eq!(look(1440, 1080, 95).tracker_at, Some((34, 784)));
    assert_eq!(look(1440, 1080, 105).tracker_at, Some((34, 791)));
    assert_eq!(look(1024, 576, 145).tracker_at, Some((20, 192)));
}

/// The spots the Options window gives at 1080p and 100 %: the fight's clear areas (`keep_clear`),
/// left and right of the cards at T 400 and below them at L 900, and the left area at L 34.
///
/// | spots | outcome | why |
/// |---|---|---|
/// | left, T 400, L 27–143 | Block | the column ends 432 − (L + 240) ≥ 49 from card 1 |
/// | left, T 400, L 144–156 | Lines | rule 1: L 144 leaves 48 |
/// | right, T 400, L 1610–1620 | Block, col = tc | col = room (1886 − L: 276 … 266) grows the shade left onto card 3 (mask left 1473 at L 1610, the card's right edge 1488); retried with col 240, it's at L − 121 ≥ 1489 |
/// | right, T 400, L 1621–1645 | Block, col = 1886 − L | room to the client's edge less 34; at L 1621, col 265 puts the mask's left at 1.4375 × 1621 − 841.125 = 1489.06 → 1489, a pixel off card 3 |
/// | right, T 400, L 1646–1675 | Block, col = tc | room ≤ 240 |
/// | below, L 900, T 787–788 | Block | the block's ink ends at T + 292 ≤ 1080 |
/// | below, L 900, T 789–824 | Lines | rule 3: T + 292 > 1080 |
/// | left, L 34, T 5–788 | Block | T + 292 ≤ 1080; ink top T − 5 ≥ 0 |
/// | left, L 34, T 789–824 | Lines | rule 3: T + 292 > 1080 |
#[test]
fn at_1080p_options_spots_fit_left_right_and_just_below_the_cards() {
    let clear = |at: (i32, i32)| keep_clear(1920, 1080, 100, at) == Clear { at, clear: true };
    let at = |l: i32, t: i32| fits(1920, 1080, Three, &moved((l, t)));
    for l in 27..=156 {
        assert!(clear((l, 400)), "L {l}: the fight's spot");
        assert_eq!(fit(at(l, 400)), if l <= 143 { Block } else { Lines }, "left L {l}");
    }
    for l in 1610..=1675 {
        assert!(clear((l, 400)), "L {l}: the fight's spot");
        let p = at(l, 400).unwrap_or_else(|| panic!("right L {l} falls back"));
        match l {
            1610..=1620 | 1646..=1675 => assert_eq!(p.col, 240.0, "L {l}: the tracker's column"),
            1621..=1645 => assert_eq!(p.col, (1920 - 34 - l) as f32, "L {l}: to the client's edge"),
            _ => unreachable!(),
        }
    }
    for t in 787..=824 {
        assert!(clear((900, t)), "T {t}: the fight's spot");
        assert_eq!(fit(at(900, t)), if t <= 788 { Block } else { Lines }, "below T {t}");
    }
    for t in 5..=824 {
        assert!(clear((34, t)), "T {t}: the fight's spot");
        assert_eq!(fit(at(34, t)), if t <= 788 { Block } else { Lines }, "left T {t}");
    }
    assert_eq!(at(1621, 400).map(|p| p.col), Some(265.0), "the retry isn't needed at L 1621");
    // The same at any Windows scale, and drawn at the spot in points.
    for (l, t) in [(34, 400), (143, 400), (1610, 400), (1640, 400), (1675, 400), (900, 787)] {
        let px = at(l, t).expect("fits");
        for ppp in [1.25, 1.5, 2.0] {
            let look = moved((l, t));
            assert_eq!(
                pick_fits(client(1920, 1080), Three, &look, Scale::new(1080, ppp)),
                Some(px),
                "@{ppp}"
            );
            let p = pick_rows(px, Some(&archmage()), 2, false, 1, Scale::new(1080, ppp));
            assert_eq!(
                p.combo.expect("drawn").title.min,
                spot(Scale::new(1080, ppp), Some((l, t))),
                "@{ppp}"
            );
        }
    }
}

#[test]
fn a_spot_whose_rows_would_leave_the_client_falls_back() {
    // The lowest spot `keep_clear` allows on the left: the fight's tracker fits there, the block's
    // rows would run past the client's bottom. 1080p: (34, 824), the ink to 824 + 292 = 1116.
    for (w, h) in [(1920, 1080), (1024, 576), (1280, 720), (2560, 1440), (1920, 1200)] {
        let want = (spot(Scale::new(h, 1.0), None).x.round() as i32, h);
        let low = keep_clear(w, h, 100, want);
        assert!(low.clear, "{w}x{h}: {low:?}");
        assert_eq!(fits(w, h, Three, &moved(low.at)), None, "{w}x{h} at {:?}", low.at);
        let s = Scale::new(h, 1.0);
        let (ink, _) = pick_largest(s, spot(s, Some(low.at)), s.len(COMBO_WIDTH));
        assert!(ink.bottom() > h as f32, "{w}x{h}: {ink:?}");
    }
    assert_eq!(keep_clear(1920, 1080, 100, (34, 1080)).at, (34, 824));
}

#[test]
fn the_mask_is_in_client_pixels_wherever_the_client_is() {
    // `ink::of` adds the client's corner itself.
    for (w, h) in [(1024, 576), (1920, 1080), (2560, 1080)] {
        let away = geometry::Rect { x: 448, y: 232, w, h };
        let at = pick_fits(away, Three, &Look::default(), Scale::new(h, 1.0));
        assert!(at.is_some(), "{w}x{h}");
        assert_eq!(at, fits(w, h, Three, &Look::default()), "{w}x{h}");
    }
}

/// Every screen, size and layout the matrix runs, with the look `look_for` resolves, and the moved
/// spots at 1080p where the plan's column isn't the tracker's or its shade grows toward card 3.
fn every_pick() -> Vec<(i32, i32, Layout, Look)> {
    let screens = [(1024, 576), (1280, 720), (1366, 768), (1920, 1080), (2560, 1440), (3840, 2160)]
        .into_iter()
        .chain([(1280, 800), (1920, 1200), (1440, 1080), (2560, 1080), (3440, 1440), (5120, 1440)]);
    let mut out = Vec::new();
    for (w, h) in screens {
        for size in (75..=145).step_by(5) {
            for layout in [Three, Four] {
                out.push((w, h, layout, look(w, h, size)));
            }
        }
    }
    let spots =
        [(1610, 400), (1620, 400), (1621, 400), (1640, 400), (1675, 400), (900, 788), (34, 788), (143, 400)];
    out.extend(spots.map(|at| (1920, 1080, Three, moved(at))));
    out
}

#[test]
fn the_pick_mask_at_the_drawn_spot_keeps_a_pixel_off_every_card() {
    let mut blocks = 0;
    for (w, h, layout, look) in every_pick() {
        let Some(at) = fits(w, h, layout, &look) else { continue };
        blocks += 1;
        for card in geometry::click_areas(client(w, h), layout) {
            assert!(a_pixel_off(at.mask, card), "{w}x{h} {layout:?} {look:?}: {:?} by {card:?}", at.mask);
        }
        // It's the largest block's, drawn where the block is.
        let s = Scale::new(h, 1.0).sized(look.tracker);
        let (ink, bounds) = pick_largest(s, pos2(at.left, at.top), at.col);
        assert_eq!(at.mask, mask_rect(bounds, s, client(w, h)), "{w}x{h}");
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        assert!(screen.contains_rect(ink), "{w}x{h} {look:?}: the ink on the client");
    }
    assert!(blocks > 100, "{blocks}");
}

#[test]
fn a_chain_keeps_the_tracker_s_own_shade_as_in_the_fight() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let p = pick_rows(at, Some(&chain()), 0, false, 0, s);
    let fight = combo_at(&chain(), 0, s, None);
    assert_eq!(p.combo.as_ref(), Some(&fight), "the fight's tracker, to the bit");
    assert_eq!((p.shade, p.ink), (fight.shade, fight.ink));
    assert_eq!((p.cooldowns, p.plan, p.why), (None, None, None));
    // On a small client the glance floor grows its rows at the pick, and its shade is its own.
    let s = Scale::new(576, 1.0);
    let at = fits(1024, 576, Three, &Look::default()).expect("fits");
    let p = pick_rows(at, Some(&chain()), 0, false, 0, s);
    assert_eq!(p.shade, combo_at(&chain(), 0, s.glanced(), None).shade);
    assert!(p.combo.expect("drawn").title.height() > combo_at(&chain(), 0, s, None).title.height());
}

#[test]
fn with_rows_one_shade_runs_from_the_tracker_s_top_to_the_last_row_and_drop() {
    for (w, h) in [(1920, 1080), (1024, 576), (2560, 1440)] {
        for ppp in [1.0, 1.25, 1.5] {
            let s = Scale::new(h, ppp);
            let at = fits(w, h, Three, &Look::default()).expect("fits");
            let col = at.col / ppp;
            let left = at.left / ppp;
            for (plan, why) in [(1, 0), (4, 0), (0, 2), (3, 4)] {
                let p = pick_rows(at, Some(&archmage()), plan, false, why, s);
                let tracker = p.combo.as_ref().expect("drawn");
                let last = p.why.or(p.plan).expect("a row");
                assert!(
                    near(p.shade.bottom(), last.bottom() + s.len(PLAN_DROP)),
                    "{w}x{h} @{ppp} {plan} {why}"
                );
                assert!(near(p.shade.top(), tracker.shade.top()), "from the tracker's shade top");
                assert!(near(p.shade.center().x, left + col * 77.0 / 240.0));
                assert!(near(p.shade.width() / 2.0, col * 182.0 / 240.0));
                assert!(p.plan.is_none_or(|r| near(r.width(), col) && near(r.left(), left)));
            }
        }
    }
}

#[test]
fn every_pick_block_drawn_lies_inside_its_mask() {
    for (w, h, layout, look) in every_pick() {
        let Some(at) = fits(w, h, layout, &look) else { continue };
        let mask = area(&at.mask);
        for ppp in [1.0, 1.5] {
            let s = Scale::new(h, ppp).sized(look.tracker);
            let (ink, bounds) = pick_largest(s, s.at(at.left, at.top), at.col / ppp);
            for combo in pick_combos().iter().map(Some).chain([None]) {
                for plan in 0..=4 {
                    for why in 0..=4 {
                        for cooldowns in [false, true] {
                            let p = pick_rows(at, combo, plan, cooldowns, why, s);
                            if p.ink.is_negative() {
                                continue;
                            }
                            let drawn = pixels(p.ink.union(p.shade), ppp);
                            let case = format!("{w}x{h} {look:?} @{ppp} {plan} {why} {cooldowns}");
                            assert!(
                                mask.expand(0.01).contains_rect(drawn),
                                "{case}: {drawn:?} out of {mask:?}"
                            );
                            assert!(
                                ink.expand(0.01).contains_rect(p.ink),
                                "{case}: the largest block's ink holds it"
                            );
                            assert!(bounds.expand(0.01).contains_rect(p.ink.union(p.shade)), "{case}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_cooldowns_row_sits_under_the_progress_row_and_the_rest_move_down() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let without = pick_rows(at, Some(&archmage()), 2, false, 0, s);
    let with = pick_rows(at, Some(&archmage()), 2, true, 0, s);
    let (a, b) = (without.combo.expect("drawn"), with.combo.expect("drawn"));
    let track = b.track.expect("a goal");
    let row = with.cooldowns.expect("its own row");
    assert_eq!(row, Rect::from_min_size(pos2(34.0, track.bottom()), vec2(300.0, COMBO_LINE)));
    assert_eq!((b.title, b.track), (a.title, a.track), "the goal's rows stay");
    assert_eq!(b.condition.expect("a hold").top(), row.bottom() + COMBO_GAPS[0], "the hold under it");
    assert_eq!(b.icons[0].top(), a.icons[0].top() + COMBO_LINE, "the icons a row lower");
    assert_eq!(with.plan.expect("a plan").top(), without.plan.expect("a plan").top() + COMBO_LINE);
    // A cooldowns row alone is a row added: one shade over the block.
    let alone = pick_rows(at, Some(&archmage()), 0, true, 0, s);
    assert!(near(alone.shade.width(), 2.0 * 300.0 * 182.0 / 240.0), "{:?}", alone.shade);
    assert!(near(alone.shade.bottom(), alone.combo.expect("drawn").icons[0].bottom() + PLAN_DROP));
}

#[test]
fn the_plan_and_the_why_stack_under_the_icons_and_a_why_alone_takes_the_tracker_s_spot() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let p = pick_rows(at, Some(&archmage()), 3, false, 2, s);
    let icons = p.combo.as_ref().expect("drawn").icons[0];
    let plan = p.plan.expect("a plan");
    assert_eq!(plan, Rect::from_min_size(pos2(34.0, icons.bottom() + 12.0), vec2(300.0, 3.0 * PLAN_ROW)));
    let why = p.why.expect("a why");
    assert_eq!(why, Rect::from_min_size(pos2(34.0, plan.bottom() + 8.0), vec2(300.0, 2.0 * COMBO_LINE)));
    // No plan: the why 8 px under the icons.
    let p = pick_rows(at, Some(&archmage()), 0, false, 1, s);
    assert_eq!(p.why.expect("a why").top(), icons.bottom() + 8.0);
    // No tracker: the named why alone at the tracker's spot, the shade from 63 px above it.
    let p = pick_rows(at, None, 0, false, 2, s);
    assert_eq!(p.why, Some(Rect::from_min_size(pos2(34.0, 360.0), vec2(300.0, 2.0 * COMBO_LINE))));
    assert_eq!((p.combo, p.plan, p.cooldowns), (None, None, None));
    assert!(near(p.shade.top(), 360.0 - 63.0) && near(p.shade.bottom(), 360.0 + 34.0 + 63.0));
    // Nothing to draw: nothing.
    let p = pick_rows(at, None, 0, false, 0, s);
    assert!(p.ink.is_negative() && p.shade.is_negative(), "{p:?}");
    // Never more than four rows: the mask holds four.
    let most = pick_rows(at, Some(&archmage()), 4, true, 4, s);
    assert_eq!(pick_rows(at, Some(&archmage()), 9, true, 7, s), most);
}

#[test]
fn the_block_is_the_same_in_points_and_pixels_at_any_windows_scale() {
    for (w, h) in [(1920, 1080), (1024, 576), (2560, 1440)] {
        let at = fits(w, h, Three, &Look::default()).expect("fits");
        let one = pick_rows(at, Some(&archmage()), 4, true, 4, Scale::new(h, 1.0));
        for ppp in [1.25, 1.5, 2.0] {
            let p = pick_rows(at, Some(&archmage()), 4, true, 4, Scale::new(h, ppp));
            for (a, b) in [(p.plan, one.plan), (p.why, one.why), (p.cooldowns, one.cooldowns)] {
                let (a, b) = (pixels(a.expect("a row"), ppp), b.expect("a row"));
                assert!((a.min - b.min).length() < 1e-3 && (a.max - b.max).length() < 1e-3, "{w}x{h} @{ppp}");
            }
            let (a, b) = (pixels(p.shade, ppp), one.shade);
            assert!((a.min - b.min).length() < 1e-3 && (a.max - b.max).length() < 1e-3, "{w}x{h} @{ppp}");
        }
    }
    // 576p at 150 %: the same column in pixels, its rows 12 px type.
    let at = fits(1024, 576, Three, &Look::default()).expect("fits");
    let s = Scale::new(576, 1.5);
    assert_eq!(pick_fits(client(1024, 576), Three, &Look::default(), s), Some(at));
    let p = pick_rows(at, Some(&archmage()), 4, false, 0, s);
    assert!(near(p.plan.expect("a plan").width() * 1.5, at.col));
    assert!(near(p.plan.expect("a plan").height() * 1.5, 4.0 * 15.75));
}

#[test]
fn pick_fits_never_panics_and_any_block_it_gives_is_clear_and_on_the_client() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    for _ in 0..20_000 {
        let (w, h) = (next(8_000) as i32 - 100, next(5_000) as i32 - 100);
        let look = Look {
            tracker: next(320) as u32,
            tracker_at: (next(4) > 0).then(|| (next(9_000) as i32 - 500, next(6_000) as i32 - 500)),
            ..Look::default()
        };
        let layout = if next(2) == 0 { Three } else { Four };
        let ppp = [1.0, 1.25, 1.5, 2.0][next(4) as usize];
        let Some(at) = pick_fits(client(w, h), layout, &look, Scale::new(h, ppp)) else { continue };
        for card in geometry::click_areas(client(w, h), layout) {
            assert!(a_pixel_off(at.mask, card), "{w}x{h} {look:?}: {at:?} by {card:?}");
        }
        let s = Scale::new(h, 1.0).sized(look.tracker);
        let (ink, _) = pick_largest(s, pos2(at.left, at.top), at.col);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        assert!(screen.contains_rect(ink), "{w}x{h} {look:?}: {at:?}");
    }
    for (w, h) in [(0, 0), (1, 1), (-5, -5), (i32::MAX, i32::MAX), (i32::MIN, 1080), (1920, i32::MAX)] {
        for at in [None, Some((0, 0)), Some((i32::MIN, i32::MAX)), Some((i32::MAX, i32::MIN))] {
            for tracker in [0, 100, u32::MAX] {
                let look = Look { tracker, tracker_at: at, ..Look::default() };
                let _ = pick_fits(client(w, h), Three, &look, Scale::new(h, 1.0));
            }
        }
    }
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "wider than the block's column")]
fn rows_on_a_scale_larger_than_the_tracker_s_are_caught() {
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let _ = pick_rows(at, Some(&archmage()), 2, false, 0, Scale::new(1080, 1.0).sized(145));
}
