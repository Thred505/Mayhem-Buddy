//! Placing the tracker on screen before a game (Options' "Place on screen"): a plain box the size of
//! the tracker's largest shape, on a game-sized frame (a monitor, in screen pixels), moved by the
//! pointer to the nearest clear spot (`place::keep_clear`), as the Options picture moves it. Pure: the
//! box window's Win32 side is the app's.

use crate::place::{self, Scale};
use augur_core::geometry::Rect;
use augur_core::settings::Choice;

/// The tracker column's top-left for `choice` on a `frame`-sized client, in client pixels (today's
/// spot when the choice keeps none), and the size it's drawn at: `place::look_for`'s.
fn column(frame: Rect, choice: &Choice) -> ((i32, i32), u32) {
    let look = place::look_for(frame.w, frame.h, choice);
    let at = look.tracker_at.unwrap_or_else(|| {
        let p = place::spot(Scale::new(frame.h, 1.0), None);
        (p.x.round() as i32, p.y.round() as i32)
    });
    (at, look.tracker)
}

/// The box on `frame` for `choice`, in screen pixels: the tracker's largest shape's ink (outlines in,
/// no shade) where and as big as a game of the frame's size draws it, out to whole pixels. `None` for
/// a frame with no pixels.
pub fn box_rect(frame: Rect, choice: &Choice) -> Option<Rect> {
    frame.pixel_size()?;
    let look = place::look_for(frame.w, frame.h, choice);
    let ink = place::largest(Scale::new(frame.h, 1.0).sized(look.tracker), look.tracker_at).0;
    let (x0, y0) = (ink.min.x.floor() as i32, ink.min.y.floor() as i32);
    let (x1, y1) = (ink.max.x.ceil() as i32, ink.max.y.ceil() as i32);
    Some(Rect {
        x: frame.x.saturating_add(x0),
        y: frame.y.saturating_add(y0),
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    })
}

/// Where a press at `cursor` (screen pixels) takes the box on `frame`: its offset from the tracker
/// column's top-left.
pub fn grab(frame: Rect, choice: &Choice, cursor: (i32, i32)) -> (i32, i32) {
    let ((x, y), _) = column(frame, choice);
    (cursor.0.saturating_sub(frame.x).saturating_sub(x), cursor.1.saturating_sub(frame.y).saturating_sub(y))
}

/// The tracker's spot with the box taken at `grab` and the pointer at `cursor` (screen pixels): the
/// column's top-left there, kept clear on the frame (`keep_clear`), as fractions of the frame. `None`
/// when that's where it is already, or the frame has no pixels.
pub fn dragged(frame: Rect, choice: &Choice, cursor: (i32, i32), grab: (i32, i32)) -> Option<[f32; 2]> {
    frame.pixel_size()?;
    let (now, size) = column(frame, choice);
    let want = (
        cursor.0.saturating_sub(frame.x).saturating_sub(grab.0),
        cursor.1.saturating_sub(frame.y).saturating_sub(grab.1),
    );
    let at = place::keep_clear(frame.w, frame.h, size, want).at;
    (at != now).then(|| [at.0 as f32 / frame.w as f32, at.1 as f32 / frame.h as f32])
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::geometry::{self, Layout};

    const HD: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

    fn on(frame: Rect, r: Rect) -> bool {
        r.x >= frame.x && r.y >= frame.y && r.x + r.w <= frame.x + frame.w && r.y + r.h <= frame.y + frame.h
    }

    #[test]
    fn the_box_is_the_tracker_s_largest_shape_where_the_game_draws_it() {
        // Today's spot at 100 %: the picture's sketch at 1080p, out to whole pixels.
        let ink = place::largest(Scale::new(1080, 1.0), None).0;
        let b = box_rect(HD, &Choice::default()).expect("a box");
        assert_eq!((b.x, b.y), (ink.min.x.floor() as i32, ink.min.y.floor() as i32));
        assert_eq!((b.x + b.w, b.y + b.h), (ink.max.x.ceil() as i32, ink.max.y.ceil() as i32));
        // Bigger at 145 %, and on a monitor left of the main one, moved by its corner.
        let big = Choice { tracker_size: 145, ..Choice::default() };
        let left = Rect { x: -2560, y: 0, w: 2560, h: 1440 };
        let b2 = box_rect(left, &big).unwrap();
        let own = box_rect(Rect { x: 0, ..left }, &big).unwrap();
        assert_eq!((b2.x + 2560, b2.y, b2.w, b2.h), (own.x, own.y, own.w, own.h));
        assert!(own.w > b.w && own.h > b.h);
        assert_eq!(box_rect(Rect { w: 0, ..HD }, &Choice::default()), None, "no pixels, no box");
    }

    #[test]
    fn a_drag_moves_the_spot_by_the_pointer_and_a_still_press_moves_nothing() {
        let choice = Choice::default();
        let b = box_rect(HD, &choice).unwrap();
        let press = (b.x + 40, b.y + 30);
        let g = grab(HD, &choice, press);
        assert_eq!(dragged(HD, &choice, press, g), None, "pressed and not moved: today's spot stays None");
        // 100 px down: a clear spot under today's (the cards are to its right; the box stays on the
        // screen).
        let at = dragged(HD, &choice, (press.0, press.1 + 100), g).expect("moved");
        let moved = Choice { tracker_at: Some(at), ..choice };
        let b2 = box_rect(HD, &moved).unwrap();
        assert_eq!((b2.x, b2.y), (b.x, b.y + 100));
        // The fractions come back to the same pixel spot: today's, 100 px lower.
        let today = place::spot(Scale::new(1080, 1.0), None);
        let (x, y) = (today.x.round() as i32, today.y.round() as i32);
        assert_eq!(place::look_for(1920, 1080, &moved).tracker_at, Some((x, y + 100)));
    }

    #[test]
    fn wherever_the_pointer_goes_the_box_stays_on_the_frame_and_off_the_cards() {
        let frames = [
            HD,
            Rect { x: 0, y: 0, w: 2560, h: 1440 },
            Rect { x: 0, y: 0, w: 1366, h: 768 },
            Rect { x: -2560, y: 0, w: 2560, h: 1440 },
        ];
        for frame in frames {
            for size in [100, 145] {
                let choice = Choice { tracker_size: size, ..Choice::default() };
                let g = (20, 20);
                let cursors = [
                    (i32::MIN, i32::MIN),
                    (i32::MAX, i32::MAX),
                    (frame.x + frame.w / 2, frame.y + frame.h / 2),
                    (frame.x - 5000, frame.y + 100),
                    (frame.x + 10, frame.y + frame.h + 900),
                ];
                for cursor in cursors {
                    let Some(at) = dragged(frame, &choice, cursor, g) else { continue };
                    let moved = Choice { tracker_at: Some(at), ..choice };
                    // Saved where it's drawn: the spot is clear already, so the game doesn't move it.
                    let px =
                        ((at[0] * frame.w as f32).round() as i32, (at[1] * frame.h as f32).round() as i32);
                    assert_eq!(
                        place::look_for(frame.w, frame.h, &moved).tracker_at,
                        Some(px),
                        "{frame:?} {size} {cursor:?}"
                    );
                    let b = box_rect(frame, &moved).unwrap();
                    assert!(on(frame, b), "{frame:?} {size} {cursor:?}: {b:?}");
                    let local = Rect { x: b.x - frame.x, y: b.y - frame.y, ..b };
                    let client = Rect { x: 0, y: 0, w: frame.w, h: frame.h };
                    for card in geometry::click_areas(client, Layout::Three) {
                        let apart = local.x + local.w <= card.x
                            || card.x + card.w <= local.x
                            || local.y + local.h <= card.y
                            || card.y + card.h <= local.y;
                        assert!(apart, "{frame:?} {size} {cursor:?}: {local:?} on {card:?}");
                    }
                }
            }
        }
    }
}
