//! The champion-select bench on the League client: where its portraits sit, and when Augur may write
//! each champion's win rate under its portrait. Pure: the game loop gives it the session's bench,
//! the client window and the clock.
//!
//! Places are fractions of the client's client area, measured on a 1920x1080 one: the client keeps
//! one 16:9 layout at every size. The numbers are AramHex's, from a Chinese client in 2026-09
//! (`lolhex/vision/champselect.py`; adapted from AramHex (github.com/czgreat/aramhex, MIT; see
//! THIRD-PARTY-NOTICES.md)), checked within a pixel on the League client at 1024x576.
//!
//! Nothing is drawn where the session and the screen can't be tied: a wrong win rate on a champion
//! is worse than none. Mayhem opens champion select with a card pick: the client shows the bench's
//! slots empty during it, and the session may list the bench before you hold a champion, so nothing
//! is drawn before you hold a champion either.

use crate::geometry::Rect;
use crate::riot::{BENCH_SLOTS, Bench};
use std::time::{Duration, Instant};

// The placement block: every number the screenshots tune, and nothing else that does.

/// On a 1920x1080 client area: slot 0's left edge, every slot's top edge, a portrait's side, and
/// the distance from one slot's left edge to the next one's.
pub const SLOT_LEFT: f32 = 528.0;
pub const SLOT_TOP: f32 = 16.0;
pub const SLOT_SIDE: f32 = 72.0;
pub const SLOT_PITCH: f32 = 88.0;
/// From a portrait's bottom edge to its label's line box, at 1080p.
pub const LABEL_GAP: f32 = 4.0;
/// The places above were checked on a League client of ours: the labels are on.
pub const LAYOUT_MEASURED: bool = true;
/// The client's shape, and how far a client area may be from it.
const ASPECT: f32 = 16.0 / 9.0;
const ASPECT_GIVE: f32 = 0.02;
/// The smallest client area drawn on: a little under the client's smallest size, 1024x576.
pub const MIN_AREA: (i32, i32) = (960, 540);
/// Answers in a row that must give the same bench before it's labelled: a bench that just changed
/// may be a swap or a reroll the screen is still drawing.
pub const SAME_READS: u32 = 2;
/// A bench read longer ago than this is too old to label.
pub const STALE: Duration = Duration::from_millis(2500);

/// How far the client area may stand out of the window DWM draws, in pixels.
const RECTS_GIVE: i32 = 2;
/// How much wider than its client area the window DWM draws may be, in pixels: the borders of a
/// framed client. A client Windows scales for DPI is wider by its scale.
const WIDTH_GIVE: i32 = 20;

/// The League client window, as far as the bench goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    /// Its client area, in screen pixels.
    pub area: Rect,
    /// The window as DWM draws it, in screen pixels.
    pub window: Rect,
    pub foreground: bool,
    pub minimized: bool,
}

/// One label: the portrait it goes under, in pixels from the client area's top-left corner, and
/// the champion's win rate in percent (50.03).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Label {
    pub slot: Rect,
    pub rate: f32,
}

/// Why nothing is drawn over the bench.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    NotMeasured,
    SwitchedOff,
    NotMayhem,
    Picking,
    NoBench,
    Unread,
    NoClient,
    Minimized,
    Behind,
    ClientRects,
    ClientShape,
    Stale,
    Changing,
    NoRates,
}

impl Hidden {
    /// For augur.log: "Bench labels: hidden (client behind another window)".
    pub fn text(self) -> &'static str {
        match self {
            Hidden::NotMeasured => "places not measured yet",
            Hidden::SwitchedOff => "turned off in the data",
            Hidden::NotMayhem => "not Mayhem",
            Hidden::Picking => "before you hold a champion",
            Hidden::NoBench => "no bench",
            Hidden::Unread => "bench not read",
            Hidden::NoClient => "no client window",
            Hidden::Minimized => "client minimized",
            Hidden::Behind => "client behind another window",
            Hidden::ClientRects => "client area doesn't match its window",
            Hidden::ClientShape => "client area not 16:9 or too small",
            Hidden::Stale => "champion select not answering",
            Hidden::Changing => "bench changing",
            Hidden::NoRates => "no win rates for these champions",
        }
    }
}

/// What the rules read at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Moment<'a> {
    /// `LAYOUT_MEASURED`, or a test's own.
    pub measured: bool,
    /// The data hasn't turned the labels off (`Reasons::bench_labels_on`).
    pub switched_on: bool,
    /// In a Mayhem champion select (queue 2400).
    pub mayhem: bool,
    /// You hold a champion: the opening card pick is over.
    pub holding: bool,
    /// The bench from the last answer, how many answers in a row gave it, and when the last came.
    pub bench: Option<&'a Bench>,
    pub reads: u32,
    pub read_at: Option<Instant>,
    pub client: Option<Client>,
    pub now: Instant,
}

/// The bench's champions, one per slot from the left. `NoBench` for none (off, or empty);
/// `Unread` for a bench that can't be tied to the slots (another shape, an id of 0, more than
/// `BENCH_SLOTS`).
pub fn champions(bench: Option<&Bench>) -> Result<&[i64], Hidden> {
    match bench {
        None | Some(Bench::Off) => Err(Hidden::NoBench),
        Some(Bench::Champions(ids)) if ids.is_empty() => Err(Hidden::NoBench),
        Some(Bench::Champions(ids)) if ids.len() > BENCH_SLOTS || ids.contains(&0) => Err(Hidden::Unread),
        Some(Bench::Champions(ids)) => Ok(ids),
        Some(Bench::Unread(_)) => Err(Hidden::Unread),
    }
}

/// The client is there, not minimized, and in front (it, or one of its popups).
pub fn shown(client: Option<Client>) -> Result<Client, Hidden> {
    let c = client.ok_or(Hidden::NoClient)?;
    if c.minimized {
        return Err(Hidden::Minimized);
    }
    if !c.foreground {
        return Err(Hidden::Behind);
    }
    Ok(c)
}

/// The client area sits inside the window as DWM draws it, give or take `RECTS_GIVE`, fills at
/// least nine tenths of its height, and is at most `WIDTH_GIVE` narrower. Rects that disagree (a
/// client Windows scales for DPI: at 125 % the height shows it, at 105–111 % only the width) can't
/// place the bench.
pub fn agrees(area: Rect, window: Rect) -> bool {
    let g = RECTS_GIVE;
    area.x >= window.x - g
        && area.y >= window.y - g
        && area.x + area.w <= window.x + window.w + g
        && area.y + area.h <= window.y + window.h + g
        && area.h * 10 >= window.h * 9
        && window.w - area.w <= WIDTH_GIVE
}

/// A client area the fractions fit: at least `MIN_AREA`, and 16:9 within `ASPECT_GIVE`.
pub fn fits(area: Rect) -> bool {
    area.w >= MIN_AREA.0
        && area.h >= MIN_AREA.1
        && (area.w as f32 / area.h as f32 - ASPECT).abs() <= ASPECT_GIVE
}

/// The last answer came within `STALE` of `now`.
pub fn fresh(read_at: Option<Instant>, now: Instant) -> bool {
    read_at.is_some_and(|at| now.saturating_duration_since(at) <= STALE)
}

/// `SAME_READS` answers in a row gave the same bench: no swap or reroll in flight.
pub fn settled(reads: u32) -> bool {
    reads >= SAME_READS
}

/// The slots in a client area `area` big, in pixels from its top-left corner, left to right.
pub fn slots(area: Rect) -> Vec<Rect> {
    let (fx, fy) = (area.w as f32 / 1920.0, area.h as f32 / 1080.0);
    let (y0, y1) = ((SLOT_TOP * fy).round() as i32, ((SLOT_TOP + SLOT_SIDE) * fy).round() as i32);
    (0..BENCH_SLOTS)
        .map(|i| {
            let left = SLOT_LEFT + SLOT_PITCH * i as f32;
            let (x0, x1) = ((left * fx).round() as i32, ((left + SLOT_SIDE) * fx).round() as i32);
            Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        })
        .collect()
}

/// The labels at `m`, each champion's win rate from `rate` (percent; `None` without a number), or
/// the first reason there are none, in the order of `Hidden`. A champion without a number gets no
/// label; the others keep theirs.
pub fn labels(m: &Moment, rate: impl Fn(i64) -> Option<f32>) -> Result<Vec<Label>, Hidden> {
    if !m.measured {
        return Err(Hidden::NotMeasured);
    }
    if !m.switched_on {
        return Err(Hidden::SwitchedOff);
    }
    if !m.mayhem {
        return Err(Hidden::NotMayhem);
    }
    if !m.holding {
        return Err(Hidden::Picking);
    }
    let ids = champions(m.bench)?;
    let client = shown(m.client)?;
    if !agrees(client.area, client.window) {
        return Err(Hidden::ClientRects);
    }
    if !fits(client.area) {
        return Err(Hidden::ClientShape);
    }
    if !fresh(m.read_at, m.now) {
        return Err(Hidden::Stale);
    }
    if !settled(m.reads) {
        return Err(Hidden::Changing);
    }
    let labels: Vec<Label> = slots(client.area)
        .into_iter()
        .zip(ids)
        .filter_map(|(slot, &id)| Some(Label { slot, rate: rate(id)? }))
        .collect();
    if labels.is_empty() { Err(Hidden::NoRates) } else { Ok(labels) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 500, y: 100, w: 1920, h: 1080 };
    const CLIENT: Client = Client { area: AREA, window: AREA, foreground: true, minimized: false };

    fn moment(bench: &Bench, now: Instant) -> Moment<'_> {
        Moment {
            measured: true,
            switched_on: true,
            mayhem: true,
            holding: true,
            bench: Some(bench),
            reads: 2,
            read_at: Some(now),
            client: Some(CLIENT),
            now,
        }
    }

    /// Annie 50.03 %, Kayle 56.35 %; Zed (238) has no number.
    fn rate(id: i64) -> Option<f32> {
        match id {
            1 => Some(50.03),
            10 => Some(56.35),
            _ => None,
        }
    }

    #[test]
    fn the_slots_are_fractions_of_the_client_area_from_its_corner() {
        let at = |w, h| slots(Rect { x: 500, y: 100, w, h });
        let r = |x, y, w, h| Rect { x, y, w, h };
        let full = at(1920, 1080);
        assert_eq!((full.len(), full[0], full[9]), (BENCH_SLOTS, r(528, 16, 72, 72), r(1320, 16, 72, 72)));
        assert!(full.windows(2).all(|w| w[1].x - w[0].x == 88), "an 88 px pitch at 1080p");
        assert_eq!((at(1280, 720)[0], at(1280, 720)[9]), (r(352, 11, 48, 48), r(880, 11, 48, 48)));
        assert_eq!((at(2560, 1440)[0], at(2560, 1440)[9]), (r(704, 21, 96, 96), r(1760, 21, 96, 96)));
    }

    #[test]
    fn on_a_1024x576_client_the_slots_are_38_or_39_px_and_46_or_47_apart() {
        let s = slots(Rect { x: 448, y: 232, w: 1024, h: 576 });
        let lefts_and_widths: Vec<(i32, i32)> = s.iter().map(|r| (r.x, r.w)).collect();
        let want = [
            (282, 38),
            (329, 38),
            (375, 39),
            (422, 39),
            (469, 39),
            (516, 39),
            (563, 39),
            (610, 39),
            (657, 38),
            (704, 38),
        ];
        assert_eq!(lefts_and_widths, want);
        assert!(s.iter().all(|r| (r.y, r.h) == (9, 38)), "{s:?}");
    }

    #[test]
    fn only_a_16_9_client_area_of_a_real_client_size_fits() {
        let fit = |w, h| fits(Rect { x: 0, y: 0, w, h });
        for (w, h) in [(1024, 576), (1280, 720), (1600, 900), (1920, 1080), (2560, 1440), (960, 540)] {
            assert!(fit(w, h), "{w}x{h}");
        }
        for (w, h) in [(1264, 681), (1920, 1040), (2560, 1080), (959, 540), (960, 539), (0, 0)] {
            assert!(!fit(w, h), "{w}x{h}");
        }
    }

    #[test]
    fn a_bench_is_tied_to_the_slots_only_in_the_shape_read() {
        let ids = |v: &[i64]| Bench::Champions(v.to_vec());
        assert_eq!(champions(Some(&ids(&[22, 157]))), Ok(&[22, 157][..]));
        assert_eq!(champions(None), Err(Hidden::NoBench));
        assert_eq!(champions(Some(&Bench::Off)), Err(Hidden::NoBench));
        assert_eq!(champions(Some(&ids(&[]))), Err(Hidden::NoBench));
        assert_eq!(champions(Some(&ids(&[22, 0, 157]))), Err(Hidden::Unread), "an id of 0: which slot?");
        assert_eq!(champions(Some(&ids(&[1; 11]))), Err(Hidden::Unread), "more than the slots");
        assert_eq!(champions(Some(&Bench::Unread("x".into()))), Err(Hidden::Unread));
    }

    #[test]
    fn only_a_client_in_front_and_not_minimized_shows_labels() {
        assert_eq!(shown(Some(CLIENT)), Ok(CLIENT));
        assert_eq!(shown(None), Err(Hidden::NoClient));
        assert_eq!(shown(Some(Client { minimized: true, ..CLIENT })), Err(Hidden::Minimized));
        assert_eq!(shown(Some(Client { foreground: false, ..CLIENT })), Err(Hidden::Behind));
        let both = Client { foreground: false, minimized: true, ..CLIENT };
        assert_eq!(shown(Some(both)), Err(Hidden::Minimized));
    }

    #[test]
    fn the_client_area_must_sit_inside_the_window_dwm_draws() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let borderless = r(448, 232, 1024, 576);
        assert!(agrees(borderless, borderless), "a borderless client: the two rects are one");
        assert!(
            agrees(r(500, 100, 1280, 720), r(492, 69, 1296, 759)),
            "a framed client: title bar and borders"
        );
        assert!(!agrees(borderless, r(448, 232, 1536, 864)), "a logical area in a physical window at 150 %");
        assert!(agrees(r(446, 230, 1028, 580), borderless), "2 px of give each way");
        assert!(!agrees(r(445, 232, 1024, 576), borderless), "3 px out");
    }

    #[test]
    fn a_client_windows_scales_for_dpi_and_every_edge_of_agrees() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let window = r(448, 232, 1280, 720);
        // Logical areas in a physical window: at 125 % the height gives it away, at 105–111 % only
        // the width does.
        assert!(!agrees(r(448, 232, 1164, 655), window), "110 %");
        assert!(!agrees(r(448, 232, 1219, 686), window), "105 %");
        assert!(!agrees(r(458, 262, 1259, 690), window), "21 px wider");
        assert!(!agrees(r(448, 232, 1024, 576), window), "125 %");
        // The width rule's edge: a frame up to 20 px wider passes.
        assert!(agrees(r(458, 262, 1260, 690), window), "20 px wider");
        // The nine-tenths rule's edge (648 of 720).
        assert!(agrees(r(448, 304, 1280, 648), window), "nine tenths");
        assert!(!agrees(r(448, 305, 1280, 647), window), "under nine tenths");
        // RECTS_GIVE on the right, the bottom and the top (the left is the test above's).
        assert!(agrees(r(450, 234, 1280, 720), window), "2 px out right and down");
        assert!(!agrees(r(451, 232, 1280, 720), window), "3 px out right");
        assert!(!agrees(r(448, 235, 1280, 720), window), "3 px out down");
        assert!(agrees(r(448, 230, 1280, 720), window), "2 px out up");
        assert!(!agrees(r(448, 229, 1280, 720), window), "3 px out up");
    }

    #[test]
    fn the_shape_rule_s_edges() {
        let fit = |w, h| fits(Rect { x: 0, y: 0, w, h });
        // 16:9 is 1.7778; ASPECT_GIVE 0.02 lets 1.7578–1.7978 through.
        assert!(fit(1024, 570), "1.7965");
        assert!(!fit(1024, 569), "1.7996");
        assert!(fit(1024, 582), "1.7595");
        assert!(!fit(1024, 583), "1.7564");
    }

    #[test]
    fn a_read_goes_stale_and_a_new_bench_waits_for_a_second_read() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert!(fresh(Some(t), ms(2500)) && !fresh(Some(t), ms(2501)) && !fresh(None, t));
        assert!(fresh(Some(ms(100)), t), "a read after the clock's now is fresh");
        assert!(!settled(0) && !settled(1) && settled(2) && settled(9));
    }

    #[test]
    fn every_champion_with_a_number_gets_a_label_on_its_slot() {
        let t = Instant::now();
        let bench = Bench::Champions(vec![10, 238, 1]);
        let s = slots(AREA);
        let want = vec![Label { slot: s[0], rate: 56.35 }, Label { slot: s[2], rate: 50.03 }];
        assert_eq!(labels(&moment(&bench, t), rate), Ok(want), "Zed has no number: no label");
        let nobody = Bench::Champions(vec![238]);
        assert_eq!(labels(&moment(&nobody, t), rate), Err(Hidden::NoRates));
    }

    #[test]
    fn a_full_bench_of_ten_gets_ten_labels_the_last_on_the_tenth_slot() {
        // A bench of ten, as the client sends it, every champion with a number here.
        let t = Instant::now();
        let ten = Bench::Champions(vec![131, 105, 805, 91, 32, 83, 84, 31, 78, 79]);
        let all = |id: i64| Some(id as f32 / 10.0);
        let got = labels(&moment(&ten, t), all).unwrap();
        let s = slots(AREA);
        assert_eq!(got.len(), BENCH_SLOTS);
        assert_eq!((got[0], got[9]), (Label { slot: s[0], rate: 13.1 }, Label { slot: s[9], rate: 7.9 }));
    }

    #[test]
    fn a_champion_taken_from_the_bench_is_replaced_in_its_own_slot() {
        // As the client does it: the taker's old champion goes into the slot taken, and
        // the others keep theirs. A champion that comes back may land in another slot.
        let t = Instant::now();
        let s = slots(AREA);
        let at = |ids: &[i64]| labels(&moment(&Bench::Champions(ids.to_vec()), t), rate);
        let annie = |i: usize| Label { slot: s[i], rate: 50.03 };
        let kayle = |i: usize| Label { slot: s[i], rate: 56.35 };
        // Annie, Zed, Lee Sin (64, no number here).
        assert_eq!(at(&[1, 238, 64]), Ok(vec![annie(0)]));
        // Zed is taken: Kayle, the taker's old champion, goes into his slot; Annie stays in hers.
        assert_eq!(at(&[1, 10, 64]), Ok(vec![annie(0), kayle(1)]));
        // Later Kayle is taken (Zed back in slot 1), then comes back in Lee Sin's slot: her label goes
        // with her.
        assert_eq!(at(&[1, 238, 10]), Ok(vec![annie(0), kayle(2)]));
    }

    #[test]
    fn the_rules_hide_the_labels_in_order() {
        let t = Instant::now();
        let bench = Bench::Champions(vec![10, 1]);
        let unread = Bench::Unread("x".into());
        let ok = moment(&bench, t);
        let wide = Client { area: Rect { w: 1920, h: 1040, ..AREA }, ..CLIENT };
        let scaled = Client { window: Rect { w: 2880, h: 1620, ..AREA }, ..CLIENT };
        let cases = [
            (Moment { measured: false, ..ok }, Hidden::NotMeasured),
            (Moment { switched_on: false, ..ok }, Hidden::SwitchedOff),
            (Moment { mayhem: false, ..ok }, Hidden::NotMayhem),
            (Moment { holding: false, ..ok }, Hidden::Picking),
            (Moment { bench: None, ..ok }, Hidden::NoBench),
            (Moment { bench: Some(&unread), ..ok }, Hidden::Unread),
            (Moment { client: None, ..ok }, Hidden::NoClient),
            (Moment { client: Some(Client { minimized: true, ..CLIENT }), ..ok }, Hidden::Minimized),
            (Moment { client: Some(Client { foreground: false, ..CLIENT }), ..ok }, Hidden::Behind),
            (Moment { client: Some(scaled), ..ok }, Hidden::ClientRects),
            (Moment { client: Some(wide), ..ok }, Hidden::ClientShape),
            (Moment { now: t + STALE + Duration::from_millis(1), ..ok }, Hidden::Stale),
            (Moment { reads: 1, ..ok }, Hidden::Changing),
        ];
        for (m, why) in cases {
            assert_eq!(labels(&m, rate), Err(why), "{why:?}");
        }
        // The gate comes first: with it off, nothing else is looked at.
        let all_wrong = Moment {
            measured: false,
            switched_on: false,
            mayhem: false,
            holding: false,
            bench: None,
            client: None,
            reads: 0,
            read_at: None,
            ..ok
        };
        assert_eq!(labels(&all_wrong, rate), Err(Hidden::NotMeasured));
        // Before you hold a champion, the client shows the slots empty, whatever the bench.
        let picking = Moment { holding: false, bench: Some(&unread), client: None, ..ok };
        assert_eq!(labels(&picking, rate), Err(Hidden::Picking));
        assert!(labels(&ok, rate).is_ok());
    }

    #[test]
    fn every_reason_reads_as_a_few_plain_words() {
        assert_eq!(Hidden::SwitchedOff.text(), "turned off in the data");
        assert_eq!(Hidden::Picking.text(), "before you hold a champion");
        assert_eq!(Hidden::Behind.text(), "client behind another window");
        assert_eq!(Hidden::ClientRects.text(), "client area doesn't match its window");
        assert_eq!(Hidden::ClientShape.text(), "client area not 16:9 or too small");
    }

    /// The portraits on a League client at 1024x576, read to the pixel from a full-screen shot:
    /// slot, and its box inside the frame ring, in client-area pixels.
    const MEASURED: [(usize, Rect); 10] = [
        (0, Rect { x: 282, y: 9, w: 39, h: 38 }),
        (1, Rect { x: 329, y: 9, w: 39, h: 38 }),
        (2, Rect { x: 376, y: 9, w: 39, h: 38 }),
        (3, Rect { x: 423, y: 9, w: 38, h: 38 }),
        (4, Rect { x: 470, y: 9, w: 38, h: 38 }),
        (5, Rect { x: 517, y: 9, w: 38, h: 38 }),
        (6, Rect { x: 564, y: 9, w: 38, h: 38 }),
        (7, Rect { x: 611, y: 9, w: 38, h: 38 }),
        (8, Rect { x: 657, y: 9, w: 39, h: 38 }),
        (9, Rect { x: 704, y: 9, w: 39, h: 38 }),
    ];
    /// AramHex's places at 1080p (`lolhex/vision/champselect.py`): left, top, side, pitch.
    const ARAMHEX: [f32; 4] = [528.0, 16.0, 72.0, 88.0];

    #[test]
    fn the_slots_land_on_the_measured_portraits_within_a_pixel_and_the_labels_are_on() {
        let got = slots(Rect { x: 0, y: 0, w: 1024, h: 576 });
        for (i, want) in MEASURED {
            let g = got[i];
            let (right, bottom) = ((g.x + g.w, want.x + want.w), (g.y + g.h, want.y + want.h));
            let off = [(g.x, want.x), (g.y, want.y), (g.w, want.w), (g.h, want.h), right, bottom];
            assert!(off.iter().all(|(g, m)| (g - m).abs() <= 1), "slot {i}: {g:?}, measured {want:?}");
        }
        // One 16:9 layout at every size: ours within 4 px of AramHex's at 1080p. Through an array,
        // not `assert!` on the consts, which clippy refuses.
        for (ours, theirs) in [SLOT_LEFT, SLOT_TOP, SLOT_SIDE, SLOT_PITCH].into_iter().zip(ARAMHEX) {
            assert!((ours - theirs).abs() <= 4.0, "{ours} against AramHex's {theirs}");
        }
        assert_eq!(LABEL_GAP, 4.0);
        let bench = Bench::Champions(vec![10]);
        let shipped = Moment { measured: LAYOUT_MEASURED, ..moment(&bench, Instant::now()) };
        assert!(labels(&shipped, rate).is_ok(), "measured: the labels are on");
    }
}
