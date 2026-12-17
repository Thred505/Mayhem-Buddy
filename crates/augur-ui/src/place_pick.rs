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
        leads: vec![],
        destiny_ids: vec![],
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
    // 1024x576: the plan's 13 px is 6.93 unglanced, 12 glanced, on a 12 × 17 / 13 = 15.69 px row.
    let small = Scale::new(576, 1.0);
    assert!(near(small.text(PLAN_TYPE), 13.0 * 576.0 / 1080.0));
    assert!(near(small.glanced().text(PLAN_TYPE), 12.0), "{}", small.glanced().text(PLAN_TYPE));
    assert!(near(small.glanced().row(PLAN_ROW, PLAN_TYPE), 12.0 * 17.0 / 13.0));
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
    // 1080p: rows 360 to 638.5 (the pick title 32.5, progress 20, cooldowns 17, 1 + hold 17, 7 +
    // icons 28, 12 + plan 68, 8 + why 68); the shade from 360 − 63 to 638.5 + 63, centre 34 + 300 ×
    // 77 / 240, half width 300 × 182 / 240; grown by 16: -113.25 to 373.75 across, 281 to 717.5 →
    // 718 down.
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let mask = geometry::Rect { x: -114, y: 281, w: 488, h: 437 };
    assert_eq!(at, PickAt { left: 34.0, top: 360.0, col: 300.0, mask });
    assert_eq!((mask.x + mask.w, mask.y + mask.h), (374, 718));
    // Rule 1's column runs as far down as the rows do.
    let s = Scale::new(1080, 1.0);
    assert_eq!(largest_pick(s, pos2(34.0, 360.0), 240.0).why.map(|r| r.bottom()), Some(638.5));
    // 576p: u = 0.533, the glance floor 12 px; rows from 192: the pick title 20 (its 16 px floor),
    // progress 15, cooldowns 15.69, 0.53 + hold 15.69, 3.73 + icons 14.93, 6.4 + plan 62.77, 4.27 +
    // why 62.77, to 413.79; the shade to 413.79 + 33.6, grown by 8.53: bottom 455.92. The column:
    // 300 u × 12 / 6.93 = 276.9, room 231 − 34.13 − 18.13 = 178.73; the mask's right 18.13 +
    // 178.73 × 259 / 240 + 8.53 = 219.55.
    let small = fits(1024, 576, Three, &Look::default()).expect("fits");
    assert!(near(small.left, 34.0 * 576.0 / 1080.0) && near(small.top, 192.0), "{small:?}");
    assert!(near(small.col, 231.0 - 64.0 * 576.0 / 1080.0 - 34.0 * 576.0 / 1080.0), "{small:?}");
    assert_eq!(small.mask, geometry::Rect { x: -69, y: 149, w: 289, h: 307 });
    assert_eq!((small.mask.x + small.mask.w, small.mask.y + small.mask.h), (220, 456));
    // 1920x1200: the column's gap to card 1 is 373 − (37.78 + 266.67) = 68.56 against 49 u = 54.44;
    // room 373 − 71.11 − 37.78 = 264.11 is under the tracker's 266.67, so the plan's column is the
    // tracker's and keeps only its gap; the mask ends at 343.33 → 344, 29 px from the card.
    let tall = fits(1920, 1200, Three, &Look::default()).expect("fits");
    let u = 1200.0 / 1080.0;
    assert!(near(tall.col, 240.0 * u) && near(373.0 - tall.left - tall.col, 68.56), "{tall:?}");
    assert_eq!((tall.mask.x + tall.mask.w, tall.mask.y + tall.mask.h), (344, 798));
}

/// The largest block on each client at today's spot and size: its ink's height under the
/// tracker's top (rule 3 holds while the top plus it stays on the client) and its mask's bottom.
///
/// | client | ink height | ink bottom | mask bottom |
/// |---|---|---|---|
/// | 1920x1080 | 283.5 | 643.5 | 718 (shade 701.5 + 16) |
/// | 1280x720 | 234.26 | 474.26 | 524 (shade 512.92 + 10.67) |
/// | 1024x576 | 224.46 | 416.46 | 456 (shade 447.39 + 8.53) |
/// | 1920x1200 | 315.0 | 715.0 | 798 (shade 779.44 + 17.78) |
/// | 2560x1440 | 378.0 | 858.0 | 957 (shade 935.33 + 21.33) |
#[test]
fn the_largest_block_s_ink_and_mask_end_on_each_client() {
    let ends = [
        (1920, 1080, 283.5, 718),
        (1280, 720, 234.26, 524),
        (1024, 576, 224.46, 456),
        (1920, 1200, 315.0, 798),
        (2560, 1440, 378.0, 957),
    ];
    for (w, h, height, bottom) in ends {
        let at = fits(w, h, Three, &Look::default()).expect("fits");
        let (ink, _) = pick_largest(Scale::new(h, 1.0), pos2(at.left, at.top), at.col);
        assert!((ink.bottom() - at.top - height).abs() < 0.01, "{w}x{h}: {}", ink.bottom() - at.top);
        assert_eq!(at.mask.y + at.mask.h, bottom, "{w}x{h}");
    }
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
/// | 4:3 1280x960 … 2880x2160, 5:4 | 3, 4 | 75–95 % | under 100 % the look moves the tracker below the cards (1440x1080: (34, 772) at 75 %, (34, 784) at 95 %, ink to 1015.3 and 1053.6); 100 %: today's spot, rule 1 (card 1 at 192); 105 % on: below at T 791, ink to 1088.4 > 1080, rule 3 |
/// | 4:3 1024x768 | 3, 4 | none | below the cards (at 75 %, (24, 549)) the floored rows' ink reaches 774.3 > 768, rule 3 |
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
    assert_eq!(look(1024, 768, 75).tracker_at, Some((24, 549)));
    // The ink bottoms it names: the largest block's rows from the look's spot.
    let ink_bottom = |w: i32, h: i32, size: u32| {
        let s = Scale::new(h, 1.0).sized(size);
        pick_largest(s, spot(s, look(w, h, size).tracker_at), s.len(COMBO_WIDTH)).0.bottom()
    };
    let bottoms = [(1440, 1080, 75, 1015.3), (1440, 1080, 95, 1053.58), (1440, 1080, 105, 1088.43)];
    for (w, h, size, bottom) in bottoms.into_iter().chain([(1024, 768, 75, 774.34)]) {
        let ink = ink_bottom(w, h, size);
        assert!((ink - bottom).abs() < 0.01, "{w}x{h} at {size} %: {ink}");
    }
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
/// | below, L 900, T 787–796 | Block | the block's ink ends at T + 283.5 ≤ 1080 |
/// | below, L 900, T 797–824 | Lines | rule 3: T + 283.5 > 1080 |
/// | left, L 34, T 5–796 | Block | T + 283.5 ≤ 1080; ink top T − 5 ≥ 0 |
/// | left, L 34, T 797–824 | Lines | rule 3: T + 283.5 > 1080 |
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
        assert_eq!(fit(at(900, t)), if t <= 796 { Block } else { Lines }, "below T {t}");
    }
    for t in 5..=824 {
        assert!(clear((34, t)), "T {t}: the fight's spot");
        assert_eq!(fit(at(34, t)), if t <= 796 { Block } else { Lines }, "left T {t}");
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
            let p = pick_rows(px, Some(&archmage()), 1, 2, false, 1, Scale::new(1080, ppp));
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
    // rows would run past the client's bottom. 1080p: (34, 824), the ink to 824 + 283.5 = 1107.5.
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
        [(1610, 400), (1620, 400), (1621, 400), (1640, 400), (1675, 400), (900, 796), (34, 796), (143, 400)];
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

/// `a` and `b` are the same rect, but for float rounding.
fn same(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 1e-3 && (a.max - b.max).length() < 1e-3
}

/// A chain with no rows added keeps the tracker's own shade: each row is the fight's moved down by
/// the pick title row's growth (+7.5 at 1080p, +5 at 576p), the shade is the tracker's own over
/// them, and the head and the needs row run the plan's column wide.
#[test]
fn a_chain_with_no_rows_added_keeps_the_tracker_s_own_shade_under_the_pick_title() {
    for (w, h, growth) in [(1920, 1080, 7.5), (1024, 576, 5.0)] {
        let s = Scale::new(h, 1.0);
        let at = fits(w, h, Three, &Look::default()).expect("fits");
        let p = pick_rows(at, Some(&chain()), 1, 0, false, 0, s);
        // The fight's tracker on the pick's glanced scale (at 1080p the glance changes nothing).
        let fight = combo_at(&chain(), 0, s.glanced(), None);
        let tracker = p.combo.as_ref().expect("drawn");
        let down = |r: Rect| r.translate(vec2(0.0, growth));
        let longer = |r: Rect| Rect { max: r.max + vec2(0.0, growth), ..r };
        assert!(same(tracker.title, longer(fight.title)), "{w}x{h}: {:?}", tracker.title);
        // The needs row: the fight's moved down, its top, left and height, the plan's column wide.
        let needs = down(fight.track.expect("needs"));
        let wide = Rect::from_min_size(needs.min, vec2(at.col, needs.height()));
        assert!(at.col > needs.width(), "{w}x{h}: the plan's column is the wider");
        assert!(same(tracker.track.expect("needs"), wide), "{w}x{h}: {:?}", tracker.track);
        assert_eq!((tracker.icons.len(), tracker.condition, fight.condition), (3, None, None));
        for (a, b) in tracker.icons.iter().zip(&fight.icons) {
            assert!(same(*a, down(*b)), "{w}x{h}");
        }
        // The tracker's own shade over them: its top and width as in the fight, its bottom lower.
        assert_eq!(p.shade, tracker.shade);
        assert!(same(p.shade, longer(fight.shade)), "{w}x{h}: {:?}", p.shade);
        // The ink: the fight's, longer, and the head the plan's column wide.
        let head = p.head.expect("a head");
        assert!(same(head, Rect::from_min_size(tracker.title.min, vec2(at.col, tracker.title.height()))));
        assert!(same(p.ink, longer(fight.ink).union(head.expand(s.fixed(COMBO_INK_MARGIN)))), "{w}x{h}");
        assert_eq!((p.cooldowns, p.plan, p.why), (None, None, None));
        // The fight keeps its own tracker, today's to the bit.
        assert_eq!(combo_at(&chain(), 0, s, None), super::today::combo(&chain(), 0, s));
    }
}

#[test]
fn the_pick_title_is_louder_than_the_fight_s_and_never_under_16_pixels() {
    let u = |h: f32| h / 1080.0;
    let sizes = [
        (1080, 26.0),
        (1200, 26.0 * u(1200.0)),
        (1440, 26.0 * u(1440.0)),
        (720, 26.0 * u(720.0)),
        (576, 16.0),
    ];
    for (h, px) in sizes {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let s = Scale::new(h, ppp);
            assert!(near(pick_title(s) * ppp, px), "{h} @{ppp}: {} px", pick_title(s) * ppp);
        }
    }
    // 28.9 px at 1200p, 34.7 at 1440p, 17.3 at 720p.
    assert!(
        [(1200, 28.89), (1440, 34.67), (720, 17.33)]
            .iter()
            .all(|(h, px)| (pick_title(Scale::new(*h, 1.0)) - px).abs() < 0.01)
    );
    // The floor binds under ~665 px tall, and under a 62 % tracker at 1080p.
    assert!(near(pick_title(Scale::new(665, 1.0)), 26.0 * u(665.0)));
    assert_eq!(pick_title(Scale::new(664, 1.0)), 16.0);
    assert!(near(pick_title(Scale::new(1080, 1.0).sized(65)), 16.9));
    assert_eq!(pick_title(Scale::new(1080, 1.0).sized(60)), 16.0);
    // Never under the fight's title, glanced, at any size; the glance's 12 px never binds on it.
    for h in [0, 300, 576, 720, 1080, 1440, 2160] {
        for size in (0..=200).step_by(5) {
            let s = Scale::new(h, 1.0).sized(size);
            assert!(pick_title(s) >= s.glanced().text(TITLE) && pick_title(s) >= 16.0, "{h} at {size} %");
        }
    }
}

/// Every row under the pick title moves down by its row's growth over the fight's glanced title
/// row: +7.5 at 1080p, +5.0 at 720p and 576p, +8.3 at 1920x1200.
#[test]
fn the_rows_under_the_pick_title_move_down_by_its_row_s_growth() {
    let tall = 7.5 * 1200.0 / 1080.0;
    for (w, h, growth) in [(1920, 1080, 7.5), (1280, 720, 5.0), (1024, 576, 5.0), (1920, 1200, tall)] {
        let s = Scale::new(h, 1.0);
        let at = fits(w, h, Three, &Look::default()).expect("fits");
        let pick = pick_rows(at, Some(&archmage()), 1, 0, false, 0, s).combo.expect("drawn");
        let fight = combo_at(&archmage(), 0, s.glanced(), None);
        assert!(near(pick.title.height(), pick_title(s) * COMBO_TITLE / TITLE), "{w}x{h}");
        let grown = pick.title.height() - fight.title.height();
        assert!(near(grown, growth), "{w}x{h}: {grown}");
        let tops = |p: &ComboPlace| {
            [p.track, p.condition, p.rule, p.icons.first().copied()].map(|r| r.expect("a row").top())
        };
        for (a, b) in tops(&pick).into_iter().zip(tops(&fight)) {
            assert!(near(a, b + growth), "{w}x{h}: {a} against {b}");
        }
        // A goal's row keeps the tracker's column: its cooldowns are judged against that.
        assert_eq!(pick.track.map(|r| r.width()), fight.track.map(|r| r.width()), "{w}x{h}");
    }
    // A champion style's two-row tip goes at the pick: its icons move up 34 − 7.5 = 26.5 at 1080p.
    let (s, at) = (Scale::new(1080, 1.0), fits(1920, 1080, Three, &Look::default()).expect("fits"));
    let fight = combo_at(&Combo { tip: Some("Dash in, waltz out.".into()), ..archmage() }, 2, s, None);
    let pick = pick_rows(at, Some(&archmage()), 1, 2, false, 0, s).combo.expect("drawn");
    assert_eq!(pick.icons[0].top(), fight.icons[0].top() - 26.5);
}

#[test]
fn the_marks_run_52_px_for_three_and_82_for_five_after_a_26_px_title() {
    let s = Scale::new(1080, 1.0);
    let runs: Vec<Option<f32>> = (1..=6).map(|full| pick_marks(full, pick_title(s), s)).collect();
    assert_eq!(runs, [Some(22.0), Some(37.0), Some(52.0), Some(67.0), Some(82.0), None]);
    assert_eq!(pick_marks(u32::MAX, pick_title(s), s), None, "past five: the count in words");
    // In points at any Windows scale, and they grow with the title: 1440p's 34.7 px.
    for ppp in [1.0, 1.25, 1.5, 2.0] {
        let s = Scale::new(1440, ppp);
        let run = pick_marks(3, pick_title(s), s).expect("marks");
        assert!(near(run * ppp, 52.0 * 1440.0 / 1080.0), "@{ppp}: {}", run * ppp);
    }
    // Under a 21 px title they keep their size at 21 px (a mark 11 × 21 / 26 = 8.9 px across):
    // 720p's 17.3 px title, 576p's 16 px.
    for (h, ppp) in [(720, 1.0), (576, 1.0), (576, 1.5)] {
        let s = Scale::new(h, ppp);
        let run = pick_marks(5, pick_title(s), s).expect("marks");
        assert!(near(run * ppp, 82.0 * 21.0 / 26.0), "{h} @{ppp}: {}", run * ppp);
    }
}

/// One scale for every mark length, the painter's and the run's: points per 1080p pixel of a
/// mark, from the title's pixels (`PICK_TITLE` gives 1 at one pixel a point), never under
/// `PIP_TITLE`'s.
#[test]
fn the_marks_scale_with_the_title_s_pixels_never_under_a_21_px_title() {
    for (h, ppp, f) in
        [(1080, 1.0, 1.0), (1440, 1.0, 4.0 / 3.0), (1440, 1.5, 4.0 / 3.0), (576, 1.0, 21.0 / 26.0)]
    {
        let s = Scale::new(h, ppp);
        let u = pip_scale(pick_title(s), s);
        assert!(near(u * ppp, f), "{h} @{ppp}: {u}");
        for full in 1..=PIPS {
            let run = (PIP_GAP + (full - 1) as f32 * PIP_STEP + PIP) * u;
            assert_eq!(pick_marks(full, pick_title(s), s), Some(run), "{h} @{ppp}, {full}");
        }
    }
    // A mark 7 px over the title's baseline at 1080p, scaled the same.
    assert_eq!(PIP_UP, 7.0);
}

#[test]
fn the_head_is_the_pick_title_s_row_the_plan_s_column_wide_in_the_ink() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    for (plan, cooldowns, why) in [(0, false, 0), (2, true, 1), (4, true, 4)] {
        let p = pick_rows(at, Some(&archmage()), 1, plan, cooldowns, why, s);
        let head = p.head.expect("a head");
        assert_eq!(head, Rect::from_min_size(pos2(34.0, 360.0), vec2(300.0, 32.5)));
        assert_eq!(head.min, p.combo.as_ref().expect("drawn").title.min);
        assert!(p.ink.contains_rect(head.expand(COMBO_INK_MARGIN)), "{:?}", p.ink);
    }
    // No tracker drawn: no head, the why alone.
    assert_eq!(pick_rows(at, None, 1, 0, false, 2, s).head, None);
    // The largest block's ink already spans the column from the title's top: the mask keeps its
    // width at any column.
    for col in [240.0, 265.0, 300.0] {
        let p = largest_pick(s, pos2(34.0, 360.0), col);
        assert!(p.ink.contains_rect(p.head.expect("a head").expand(COMBO_INK_MARGIN)));
        assert_eq!((p.ink.left(), p.ink.right()), (34.0 - 12.0 - 5.0, 34.0 + col + 5.0), "{col}");
    }
}

/// Where the glance floor grows the plan's 13 px type, its column grows with it (`g` = 12 px over
/// its type), to `PLAN_COLUMN` × 12 / 13 = 276.9 where the type isn't floored, up to its room:
///
/// | client | tracker | col | mask right vs card 1 |
/// |---|---|---|---|
/// | 1600x900 | 100 % | 276.9 (250 at 16 px type) | 341 vs 360 |
/// | 1366x768 | 100 % | 237.3, its room | 292 vs 307 |
/// | 1920x1080 | 75 % | 270: the type's 10 px floor, 225 × 1.2 | 342 vs 432 |
/// | 1920x1080 | 80–90 % | 276.9 | 349 vs 432 |
///
/// Where it was pinned it stays: 1080p 300, 720p 222.7 and 576p 178.7 (their room), 140 % 336.
#[test]
fn the_plan_s_column_grows_where_the_glance_floor_grows_its_type() {
    let at = |w: i32, h: i32, size: u32| fits(w, h, Three, &look(w, h, size)).expect("fits");
    let card = |w: i32, h: i32| geometry::click_areas(client(w, h), Three)[0];
    let wide = PLAN_COLUMN * 12.0 / 13.0;
    let p = at(1600, 900, 100);
    assert!(near(p.col, wide), "{p:?}");
    assert_eq!((p.mask.x + p.mask.w, card(1600, 900).x), (341, 360));
    // 1366x768: its room, 64 px off card 1.
    let p = at(1366, 768, 100);
    let u = 768.0 / 1080.0;
    assert!(near(p.col, 307.0 - 64.0 * u - p.left) && near(p.col, 237.31), "{p:?}");
    assert_eq!((p.mask.x + p.mask.w, card(1366, 768).x), (292, 307));
    // 1080p trackers: 75 % floors the type to 10 px; 80–90 % don't, and stay under 12 px.
    for (size, col, right) in [(75, 270.0, 342), (80, wide, 349), (85, wide, 349), (90, wide, 349)] {
        let p = at(1920, 1080, size);
        assert!(near(p.col, col) && p.mask.x + p.mask.w == right, "{size} %: {p:?}");
    }
    assert!(near(at(1920, 1080, 95).col, 285.0), "12.35 px: not grown");
    // Unchanged where it was pinned.
    assert_eq!((at(1920, 1080, 100).col, at(1920, 1080, 140).col), (300.0, 336.0));
    assert!(near(at(1280, 720, 100).col, 288.0 - 98.0 * 720.0 / 1080.0), "{:?}", at(1280, 720, 100));
    assert!(near(at(1024, 576, 100).col, 231.0 - 98.0 * 576.0 / 1080.0));
}

/// 1280x720 on the left at L 23 (34 × 2 / 3): the block fits down to T 485, where its ink ends at
/// T + 234.26 ≤ 720 (rule 3); every spot is the fight's.
#[test]
fn at_720p_a_left_spot_fits_down_to_t_485() {
    let low = keep_clear(1280, 720, 100, (23, 720)).at.1;
    assert!(low > 485, "{low}");
    for t in 4..=low {
        let at = (23, t);
        assert_eq!(keep_clear(1280, 720, 100, at), Clear { at, clear: true }, "T {t}: the fight's spot");
        assert_eq!(fit(fits(1280, 720, Three, &moved(at))), if t <= 485 { Block } else { Lines }, "T {t}");
    }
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
                let p = pick_rows(at, Some(&archmage()), 1, plan, false, why, s);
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
                for needs in [1, NEEDS_ROWS] {
                    for plan in 0..=4 {
                        for why in 0..=4 {
                            for cooldowns in [false, true] {
                                let p = pick_rows(at, combo, needs, plan, cooldowns, why, s);
                                if p.ink.is_negative() {
                                    continue;
                                }
                                let drawn = pixels(p.ink.union(p.shade), ppp);
                                let case =
                                    format!("{w}x{h} {look:?} @{ppp} {plan} {why} {cooldowns} {needs}");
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
}

#[test]
fn the_cooldowns_row_sits_under_the_progress_row_and_the_rest_move_down() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let without = pick_rows(at, Some(&archmage()), 1, 2, false, 0, s);
    let with = pick_rows(at, Some(&archmage()), 1, 2, true, 0, s);
    let (a, b) = (without.combo.expect("drawn"), with.combo.expect("drawn"));
    let track = b.track.expect("a goal");
    let row = with.cooldowns.expect("its own row");
    assert_eq!(row, Rect::from_min_size(pos2(34.0, track.bottom()), vec2(300.0, COMBO_LINE)));
    assert_eq!((b.title, b.track), (a.title, a.track), "the goal's rows stay");
    assert_eq!(b.condition.expect("a hold").top(), row.bottom() + COMBO_GAPS[0], "the hold under it");
    assert_eq!(b.icons[0].top(), a.icons[0].top() + COMBO_LINE, "the icons a row lower");
    assert_eq!(with.plan.expect("a plan").top(), without.plan.expect("a plan").top() + COMBO_LINE);
    // A cooldowns row alone is a row added: one shade over the block.
    let alone = pick_rows(at, Some(&archmage()), 1, 0, true, 0, s);
    assert!(near(alone.shade.width(), 2.0 * 300.0 * 182.0 / 240.0), "{:?}", alone.shade);
    assert!(near(alone.shade.bottom(), alone.combo.expect("drawn").icons[0].bottom() + PLAN_DROP));
}

#[test]
fn a_chain_with_no_plan_grows_its_needs_row_and_the_rest_move_down() {
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let s = Scale::new(1080, 1.0);
    let c = chain();
    let row = s.glanced().row(COMBO_TRACK, NUMBER);
    let one = pick_rows(at, Some(&c), 1, 0, false, 2, s);
    for n in 1..=NEEDS_ROWS {
        let p = pick_rows(at, Some(&c), n, 0, false, 2, s);
        let (a, b) = (one.combo.as_ref().unwrap(), p.combo.as_ref().unwrap());
        let track = b.track.expect("the needs row");
        let more = row * (n - 1) as f32;
        assert!(near(track.height(), row * n as f32), "{n}: {track:?}");
        assert!(near(track.width(), at.col), "{n}: the plan's column wide");
        assert_eq!(track.min, a.track.unwrap().min, "{n}: it starts where it did");
        for (x, y) in a.icons.iter().zip(&b.icons) {
            assert!(near(y.top(), x.top() + more), "{n}: the icons move down by the rows added");
        }
        let (wa, wb) = (one.why.unwrap(), p.why.unwrap());
        assert!(near(wb.top(), wa.top() + more), "{n}: the why moves down too");
        assert!(p.shade.bottom() >= wb.bottom(), "{n}: one shade over all");
    }
    // Past the cap, the cap; none asked is one.
    assert_eq!(
        pick_rows(at, Some(&c), NEEDS_ROWS + 3, 0, false, 2, s),
        pick_rows(at, Some(&c), NEEDS_ROWS, 0, false, 2, s)
    );
    assert_eq!(pick_rows(at, Some(&c), 0, 0, false, 2, s), one);
}

#[test]
fn a_wrapped_chain_alone_takes_the_block_s_shade() {
    // Wrapped, its rows run the plan's column wide, past the tracker's own ellipse: one shade
    // over them, as for any row added.
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let s = Scale::new(1080, 1.0);
    let p = pick_rows(at, Some(&chain()), 3, 0, false, 0, s);
    let tracker = p.combo.as_ref().expect("drawn");
    assert_ne!(p.shade, tracker.shade, "not the tracker's own");
    assert!(near(p.shade.width(), 2.0 * at.col * 182.0 / 240.0), "{:?}", p.shade);
    assert!(near(p.shade.bottom(), tracker.icons[0].bottom() + PLAN_DROP), "{:?}", p.shade);
    // Unwrapped and alone, it keeps the tracker's own.
    let one = pick_rows(at, Some(&chain()), 1, 0, false, 0, s);
    assert_eq!(one.shade, one.combo.as_ref().unwrap().shade);
}

#[test]
fn the_needs_row_keeps_one_row_beside_a_plan_and_on_a_goal() {
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let s = Scale::new(1080, 1.0);
    let c = chain();
    assert_eq!(pick_rows(at, Some(&c), 3, 2, false, 0, s), pick_rows(at, Some(&c), 1, 2, false, 0, s));
    let goal = archmage();
    assert_eq!(pick_rows(at, Some(&goal), 3, 0, true, 0, s), pick_rows(at, Some(&goal), 1, 0, true, 0, s));
}

#[test]
fn a_wrapped_needs_row_with_a_cooldowns_row_keeps_it_right_under() {
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let s = Scale::new(1080, 1.0);
    let row = s.glanced().row(COMBO_TRACK, NUMBER);
    let p = pick_rows(at, Some(&chain()), 3, 0, true, 0, s);
    let c = p.combo.as_ref().unwrap();
    let track = c.track.unwrap();
    let cooldowns = p.cooldowns.expect("the cooldowns row");
    // The track is three rows, the cooldowns right under it, the icons under both.
    assert!(near(track.height(), 3.0 * row), "{track:?}");
    assert!(near(cooldowns.top(), track.bottom()));
    assert!(c.icons[0].top() >= cooldowns.bottom() - 0.01, "{:?} {cooldowns:?}", c.icons[0]);
}

#[test]
fn a_chain_at_its_most_needs_rows_lies_inside_the_largest_block_everywhere() {
    // The tallest chain block: `NEEDS_ROWS` needs rows, cooldowns, a hold, `ITEMS` items, four why rows.
    let tall =
        Combo { condition: Some("Hold Q".into()), items: (0..ITEMS as i64).map(item).collect(), ..chain() };
    for (w, h, layout, look) in every_pick() {
        let Some(at) = fits(w, h, layout, &look) else { continue };
        let mask = area(&at.mask);
        for ppp in [1.0, 1.5, 2.0] {
            let s = Scale::new(h, ppp).sized(look.tracker);
            let (ink, bounds) = pick_largest(s, s.at(at.left, at.top), at.col / ppp);
            for cooldowns in [false, true] {
                for why in 0..=WHY_ROWS {
                    let p = pick_rows(at, Some(&tall), NEEDS_ROWS, 0, cooldowns, why, s);
                    let case = format!("{w}x{h} {look:?} @{ppp} {cooldowns} {why}");
                    assert!(ink.expand(0.01).contains_rect(p.ink), "{case}: inside the largest's ink");
                    assert!(bounds.expand(0.01).contains_rect(p.ink.union(p.shade)), "{case}: and bounds");
                    assert!(
                        mask.expand(0.01).contains_rect(pixels(p.ink.union(p.shade), ppp)),
                        "{case}: mask"
                    );
                }
            }
        }
    }
}

#[test]
fn the_plan_and_the_why_stack_under_the_icons_and_a_why_alone_takes_the_tracker_s_spot() {
    let s = Scale::new(1080, 1.0);
    let at = fits(1920, 1080, Three, &Look::default()).expect("fits");
    let p = pick_rows(at, Some(&archmage()), 1, 3, false, 2, s);
    let icons = p.combo.as_ref().expect("drawn").icons[0];
    let plan = p.plan.expect("a plan");
    assert_eq!(plan, Rect::from_min_size(pos2(34.0, icons.bottom() + 12.0), vec2(300.0, 3.0 * PLAN_ROW)));
    let why = p.why.expect("a why");
    assert_eq!(why, Rect::from_min_size(pos2(34.0, plan.bottom() + 8.0), vec2(300.0, 2.0 * COMBO_LINE)));
    // No plan: the why 8 px under the icons.
    let p = pick_rows(at, Some(&archmage()), 1, 0, false, 1, s);
    assert_eq!(p.why.expect("a why").top(), icons.bottom() + 8.0);
    // No tracker: the named why alone at the tracker's spot, the shade from 63 px above it.
    let p = pick_rows(at, None, 1, 0, false, 2, s);
    assert_eq!(p.why, Some(Rect::from_min_size(pos2(34.0, 360.0), vec2(300.0, 2.0 * COMBO_LINE))));
    assert_eq!((p.combo, p.plan, p.cooldowns), (None, None, None));
    assert!(near(p.shade.top(), 360.0 - 63.0) && near(p.shade.bottom(), 360.0 + 34.0 + 63.0));
    // Nothing to draw: nothing.
    let p = pick_rows(at, None, 1, 0, false, 0, s);
    assert!(p.ink.is_negative() && p.shade.is_negative(), "{p:?}");
    // Never more than four rows: the mask holds four.
    let most = pick_rows(at, Some(&archmage()), 1, 4, true, 4, s);
    assert_eq!(pick_rows(at, Some(&archmage()), 1, 9, true, 7, s), most);
}

#[test]
fn the_block_is_the_same_in_points_and_pixels_at_any_windows_scale() {
    for (w, h) in [(1920, 1080), (1024, 576), (2560, 1440)] {
        let at = fits(w, h, Three, &Look::default()).expect("fits");
        let one = pick_rows(at, Some(&archmage()), 1, 4, true, 4, Scale::new(h, 1.0));
        for ppp in [1.25, 1.5, 2.0] {
            let p = pick_rows(at, Some(&archmage()), 1, 4, true, 4, Scale::new(h, ppp));
            let rows =
                [(p.head, one.head), (p.plan, one.plan), (p.why, one.why), (p.cooldowns, one.cooldowns)];
            for (a, b) in rows {
                assert!(same(pixels(a.expect("a row"), ppp), b.expect("a row")), "{w}x{h} @{ppp}");
            }
            assert!(same(pixels(p.shade, ppp), one.shade), "{w}x{h} @{ppp}");
        }
    }
    // 576p at 150 %: the same column in pixels, its rows 12 px type.
    let at = fits(1024, 576, Three, &Look::default()).expect("fits");
    let s = Scale::new(576, 1.5);
    assert_eq!(pick_fits(client(1024, 576), Three, &Look::default(), s), Some(at));
    let p = pick_rows(at, Some(&archmage()), 1, 4, false, 0, s);
    assert!(near(p.plan.expect("a plan").width() * 1.5, at.col));
    assert!(near(p.plan.expect("a plan").height() * 1.5, 4.0 * 12.0 * 17.0 / 13.0));
    assert!(near(p.head.expect("a head").height() * 1.5, 16.0 * 25.0 / 20.0), "the 16 px title's row");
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
    let _ = pick_rows(at, Some(&archmage()), 1, 2, false, 0, Scale::new(1080, 1.0).sized(145));
}
