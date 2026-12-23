//! Placing the tracker on screen before a game (Options' "Place on screen"): a plain box the size of
//! the tracker's largest shape, on a game-sized frame (a monitor, in screen pixels), moved by the
//! pointer to the nearest clear spot (`place::keep_clear`), as the Options picture moves it. Pure: the
//! box window's Win32 side is the app's.

use crate::place::{self, Scale};
use crate::theme::{BG, TEXT};
use augur_core::geometry::Rect;
use augur_core::settings::Choice;
use egui::{CursorIcon, Stroke, StrokeKind, Ui};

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

/// The box: the windows' ground, mostly opaque; a light outline; its corners.
const GROUND: f32 = 0.85;
const OUTLINE: f32 = 1.5;
const CORNER: u8 = 6;

/// The box window's pointer, across passes.
#[derive(Debug, Default)]
pub struct Placer {
    held: Option<Held>,
}

/// While the primary button holds the box.
#[derive(Debug, Clone, Copy)]
struct Held {
    /// Where it was taken (`grab`).
    grab: (i32, i32),
    /// The cursor at the press. Nothing moves until the cursor leaves it, so a press alone never
    /// snaps the box.
    from: (i32, i32),
    /// The cursor has left it: from then on the box follows every pass, back to it too.
    moved: bool,
}

impl Placer {
    /// One pass of the box window, whose client area is the box: paint the box over it. A press of
    /// the primary button takes the box at `cursor` (screen pixels; `None` when Windows can't say),
    /// and while that button is down it follows `cursor` (`dragged`). Gives the spot it moved to.
    pub fn pass(
        &mut self,
        ui: &mut Ui,
        frame: Rect,
        choice: &Choice,
        cursor: Option<(i32, i32)>,
    ) -> Option<[f32; 2]> {
        let (pressed, down) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
        if pressed && let Some(c) = cursor {
            self.held = Some(Held { grab: grab(frame, choice, c), from: c, moved: false });
        }
        let moved = match (self.held.as_mut(), cursor) {
            (Some(held), Some(c)) if held.moved || c != held.from => {
                held.moved = true;
                dragged(frame, choice, c, held.grab)
            }
            _ => None,
        };
        if !down {
            self.held = None;
        }
        ui.ctx().set_cursor_icon(if self.held.is_some() { CursorIcon::Grabbing } else { CursorIcon::Grab });
        let r = ui.ctx().viewport_rect().shrink(OUTLINE / 2.0);
        ui.painter().rect(
            r,
            CORNER,
            BG.gamma_multiply(GROUND),
            Stroke::new(OUTLINE, TEXT),
            StrokeKind::Middle,
        );
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{self, Scale};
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

    fn pass_with(
        p: &mut Placer,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        choice: &Choice,
        cursor: Option<(i32, i32)>,
    ) -> (Option<[f32; 2]>, egui::FullOutput) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(260.0, 460.0))),
            events,
            ..Default::default()
        };
        let mut moved = None;
        let mut out = ctx.run_ui(input, |ui| moved = p.pass(ui, HD, choice, cursor));
        out.textures_delta.clear();
        (moved, out)
    }

    fn button(pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: egui::pos2(40.0, 30.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_box_follows_the_pointer_while_the_button_holds_it() {
        let (ctx, mut p, choice) = (egui::Context::default(), Placer::default(), Choice::default());
        let b = box_rect(HD, &choice).unwrap();
        let start = (b.x + 40, b.y + 30);
        pass_with(
            &mut p,
            &ctx,
            vec![egui::Event::PointerMoved(egui::pos2(40.0, 30.0))],
            &choice,
            Some(start),
        );
        let (moved, out) = pass_with(&mut p, &ctx, vec![button(true)], &choice, Some(start));
        assert_eq!(moved, None, "taken, not moved");
        assert_eq!(out.platform_output.cursor_icon, egui::CursorIcon::Grabbing);
        let (moved, _) = pass_with(&mut p, &ctx, vec![], &choice, Some((start.0, start.1 + 100)));
        let at = moved.expect("it follows the pointer");
        assert_eq!(dragged(HD, &choice, (start.0, start.1 + 100), grab(HD, &choice, start)), Some(at));
        // Let go: no more moves, whatever the pointer does.
        let (_, out) = pass_with(&mut p, &ctx, vec![button(false)], &choice, Some((start.0, start.1 + 100)));
        assert_eq!(out.platform_output.cursor_icon, egui::CursorIcon::Grab);
        let (moved, _) = pass_with(&mut p, &ctx, vec![], &choice, Some((start.0, start.1 + 200)));
        assert_eq!(moved, None);
    }

    #[test]
    fn without_the_primary_button_or_the_cursor_the_box_stays() {
        let (ctx, mut p, choice) = (egui::Context::default(), Placer::default(), Choice::default());
        let b = box_rect(HD, &choice).unwrap();
        let start = (b.x + 40, b.y + 30);
        let right = egui::Event::PointerButton {
            pos: egui::pos2(40.0, 30.0),
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        pass_with(&mut p, &ctx, vec![right], &choice, Some(start));
        // The right button is still held.
        let (moved, _) = pass_with(&mut p, &ctx, vec![], &choice, Some((start.0, start.1 + 100)));
        assert_eq!(moved, None, "the right button takes nothing");
        let mut p = Placer::default();
        pass_with(&mut p, &ctx, vec![button(false)], &choice, Some(start));
        pass_with(&mut p, &ctx, vec![button(true)], &choice, None);
        assert_eq!(pass_with(&mut p, &ctx, vec![], &choice, None).0, None, "no cursor: nothing to follow");
    }

    #[test]
    fn a_press_that_doesn_t_move_never_moves_the_box() {
        // 4:3: today's spot (kept as it is at 100 %) isn't clear here, so a snap on the press alone
        // would move it.
        let frame = Rect { x: 0, y: 0, w: 1440, h: 1080 };
        let today = place::spot(Scale::new(1080, 1.0), None);
        let today = (today.x.round() as i32, today.y.round() as i32);
        assert_ne!(place::keep_clear(1440, 1080, 100, today).at, today, "today's spot isn't clear at 4:3");
        let (ctx, mut p, choice) = (egui::Context::default(), Placer::default(), Choice::default());
        let b = box_rect(frame, &choice).unwrap();
        let start = (b.x + 40, b.y + 30);
        let at = |p: &mut Placer, events: Vec<egui::Event>, cursor: (i32, i32)| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(260.0, 460.0))),
                events,
                ..Default::default()
            };
            let mut moved = None;
            ctx.run_ui(input, |ui| moved = p.pass(ui, frame, &choice, Some(cursor))).textures_delta.clear();
            moved
        };
        at(&mut p, vec![egui::Event::PointerMoved(egui::pos2(40.0, 30.0))], start);
        assert_eq!(at(&mut p, vec![button(true)], start), None, "the press");
        assert_eq!(at(&mut p, vec![], start), None, "held still");
        assert_eq!(at(&mut p, vec![button(false)], start), None, "let go where it was taken");
        // A real move does move it.
        at(&mut p, vec![button(true)], start);
        assert!(at(&mut p, vec![], (start.0, start.1 + 100)).is_some());
    }

    #[test]
    fn dragged_away_and_back_to_the_press_the_box_is_back_where_it_was_taken() {
        let (ctx, mut p, choice) = (egui::Context::default(), Placer::default(), Choice::default());
        let b = box_rect(HD, &choice).unwrap();
        let start = (b.x + 40, b.y + 30);
        pass_with(
            &mut p,
            &ctx,
            vec![egui::Event::PointerMoved(egui::pos2(40.0, 30.0))],
            &choice,
            Some(start),
        );
        pass_with(&mut p, &ctx, vec![button(true)], &choice, Some(start));
        // Away: the app keeps the spot, and the next pass draws from it.
        let away = pass_with(&mut p, &ctx, vec![], &choice, Some((start.0, start.1 + 100))).0.expect("moved");
        let choice = Choice { tracker_at: Some(away), ..choice };
        // Back on the press's pixel: the box is where it was taken.
        let back = pass_with(&mut p, &ctx, vec![], &choice, Some(start)).0.expect("it follows back");
        let b2 = box_rect(HD, &Choice { tracker_at: Some(back), ..choice }).unwrap();
        assert_eq!(b2, b);
    }

    #[test]
    fn the_box_is_painted_over_the_whole_window() {
        let (ctx, mut p) = (egui::Context::default(), Placer::default());
        let (_, out) = pass_with(&mut p, &ctx, vec![], &Choice::default(), None);
        let rects: Vec<egui::Rect> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Rect(r) => Some(r.rect),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 1, "{rects:?}");
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(260.0, 460.0));
        assert!(rects[0].expand(1.0).contains_rect(window), "{rects:?}");
    }
}
