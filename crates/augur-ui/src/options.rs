//! The Options window: where the tracker sits and how big it is, the card notes' size and look, the
//! logs, and Reset all. Three groups set apart by space alone: no frames, headings or help. Every
//! change shows at once in the window's screen and sample, and goes out in the pass's `changed`, for
//! the app to draw with and save; while the tracker is placed on screen, every change waits for Save.

use crate::overlay::{self, ItemIcons};
use crate::place::{self, COMBO_LEFT, COMBO_TOP, Scale};
use crate::status::{Action, View};
use crate::theme::{self, Around, BG, BUTTON, CARD, CONDITION, DATA, INK, MAIN_WIDTH, QUIET, SUB, TEXT};
use crate::{brand, combo, fonts};
use augur_core::game::Status;
use augur_core::geometry::{self, Layout};
use augur_core::overlay::{Card, Grade, Look, Overlay};
use augur_core::settings::{CARD_SIZES, CardLook, Choice, STEP, TRACKER_SIZES};
use egui::emath::TSTransform;
use egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, Event, EventFilter, IconData, Id, Key,
    LayerId, Mesh, Modifiers, Order, PointerButton, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    StrokeKind, SystemTheme, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long "Delete all logs?" and "Reset all options?" ask before the buttons come back.
pub const ASK_FOR: Duration = Duration::from_secs(5);
/// How long the row says "Logs cleared" once the game loop has cleared them.
pub const CLEARED_FOR: Duration = Duration::from_secs(2);
/// How long the logs row ignores clicks, Enter and Space after it changes. The question has two
/// slots where the buttons had two, so the second click of a double click on Clear logs would land
/// on Yes. Longer than a double click's gap.
pub const SETTLE_FOR: Duration = Duration::from_millis(500);
/// At the logs row's left after a save failed; the reason is in augur.log.
pub const SAVE_FAILED: &str = "Couldn't save";

/// The side padding and the column (the main window's 400 points), and the padding above and below.
const PAD_X: f32 = 28.0;
const COLUMN: f32 = MAIN_WIDTH - 2.0 * PAD_X;
const PAD_Y: f32 = 24.0;
/// Space inside a group and between groups; from the sample's line to its card; from the looks to
/// the Card notes row, a pair.
const INSIDE: f32 = 12.0;
const BETWEEN: f32 = 26.0;
const LINE_TO_CARD: f32 = 16.0;
const LOOKS_TO_SIZE: f32 = 6.0;
/// Every control row: the sliders, the looks, the logs.
const ROW: f32 = theme::BUTTON_ROW;

/// The screen: a 1920 × 1080 game, 16:9, at `PER_PX` points a pixel, on the button ground with 6 pt
/// corners. The card spots: 1 pt outlines with 3 pt corners.
const SCREEN: Vec2 = vec2(344.0, 193.5);
const GAME: (i32, i32) = (1920, 1080);
const PER_PX: f32 = 344.0 / 1920.0;
const SCREEN_CORNER: f32 = 6.0;
const SPOT: f32 = 1.0;
const SPOT_CORNER: f32 = 3.0;
/// Today's spot: the tracker column's top-left at 1080p.
const TODAY: (i32, i32) = (COMBO_LEFT as i32, COMBO_TOP as i32);
/// An arrow key moves the tracker 1 % of the screen: 19.2 by 10.8 pixels, in whole pixels.
const NUDGE: (i32, i32) = (19, 11);
/// A press on the screen this soon after the window came to the front is the one that brought it.
const ACTIVATING: Duration = Duration::from_millis(100);
/// The schematic: its dashes' width at 100 %, its items' grey squares and their corners, and the
/// title's pen stroke as a part of the column's width.
const DASH: f32 = 1.5;
const ITEM: Color32 = Color32::from_rgb(0x5a, 0x6b, 0x70);
const ITEM_CORNER: f32 = 1.0;
const TITLE_STROKE: f32 = 0.6;

/// A slider row: the name, then the rail from `RAIL_LEFT` into the column to `RAIL_END` before the
/// value's cell (sized for `WIDEST`), then Reset. The rail is `RAIL` points; the knob `KNOB` in
/// radius.
const RAIL_LEFT: f32 = 92.0;
const RAIL_END: f32 = 16.0;
const RAIL: f32 = 2.0;
const KNOB: f32 = 7.0;
const WIDEST: &str = "145%";
const RESET: &str = "Reset";

/// The looks row: names `LOOK_GAP` apart, each with a hit rect `LOOK_PAD` past it each side, the
/// row's height. The names sit `LOOK_LIFT` above the row's middle, with the chosen one's pen stroke
/// `STROKE_DROP` under its top.
const LOOK_GAP: f32 = 24.0;
const LOOK_PAD: f32 = 8.0;
const LOOK_CORNER: f32 = 6.0;
const LOOK_LIFT: f32 = 3.0;
const STROKE_DROP: f32 = 13.0;

/// The sample: the line's box (the one-line row at 100 %) and the card body's (the scrim at 100 %);
/// how far the line's ink reaches past its box (its outline above, its drop copy below), and the
/// card's past its sides and foot; the fade at the body's top (under the marks: the scrim is clear
/// there) and at its sides (over the scrim's edges, short of the note's box, which ends 14 points
/// in at 100 %).
const LINE_BOX: f32 = place::LINE_ROWS[0];
const BODY: f32 = 107.0;
const LINE_ABOVE: f32 = 4.0;
const LINE_BELOW: f32 = 6.0;
const CARD_EDGE: f32 = 2.0;
const FADE: f32 = 16.0;
const SIDE_FADE: f32 = 10.0;
const SAMPLE_LINE: &str = "Durand shield";
const SAMPLE_NOTE: &str = "✦ Builds Durand shield (2 of 3)";
const SAMPLE_RATE: f32 = 52.6;
const SAMPLE_LAYERS: [&str; 2] = ["augur-options-sample-line", "augur-options-sample-card"];

/// The logs row's words.
const CLEAR: &str = "Clear logs";
const OPEN: &str = "Open logs";
const ASK: &str = "Delete all logs?";
const CLEARED: &str = "Logs cleared";
/// The row under the screen's words.
const PLACE: &str = "Place on screen";
const SAVE: &str = "Save";
const CANCEL: &str = "Cancel";
/// The foot row's other question: every option back to today's.
const RESET_ALL: &str = "Reset all";
const RESET_ASK: &str = "Reset all options?";

/// One pass's result.
#[derive(Debug, PartialEq)]
pub struct Pass {
    /// `OpenLogs` (Open logs) or `ClearYes` (the Yes to "Delete all logs?"), for the app; else `None`.
    pub action: Action,
    /// The player's options, when this pass changed them: to draw with and to save.
    pub changed: Option<Choice>,
    /// `InnerSize` until the window's height fits its content, as `Shell::frame` asks; none once it
    /// fits.
    pub commands: Vec<ViewportCommand>,
    /// Draw again after this long without input: the logs row's next change by itself.
    pub repaint_after: Option<Duration>,
    /// Placing began or ended this pass: the main window draws again, to make or close the box's
    /// window.
    pub placing_changed: bool,
}

/// The Options window's content, made at each opening.
pub struct Options {
    choice: Choice,
    /// While a drag on the screen moves the tracker: where in the block it was taken, in 1080p
    /// pixels from the column's top-left.
    grab: Option<Vec2>,
    /// The last press on the screen came while the window was in front: it may move the tracker.
    live: bool,
    /// Whether the window had the focus at the last pass, and when it last came to the front.
    focused: bool,
    came: Option<Instant>,
    /// The sample: a 1080p screen's overlay, made for the window's pixels per point.
    sample: Option<(f32, Overlay)>,
    /// Never filled: the sample has no tracker.
    icons: ItemIcons,
    logs: LogsRow,
    /// While the tracker is placed on screen: the options the app had when placing began. Nothing
    /// goes out until Save; Cancel puts these back.
    placing: Option<Choice>,
    /// Placing just ended: Place on screen takes the keyboard's focus.
    focus_place: bool,
}

/// What the row under the screen was pressed for.
enum Placed {
    None,
    Start,
    Save,
    Cancel,
}

impl Options {
    /// The window for the player's `choice`, its logs row from the clear count in `view`.
    pub fn new(choice: Choice, view: &View) -> Options {
        Options {
            choice,
            grab: None,
            live: false,
            focused: true,
            came: None,
            sample: None,
            icons: ItemIcons::default(),
            logs: LogsRow::new(view),
            placing: None,
            focus_place: false,
        }
    }

    /// The options as the window shows them.
    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// Whether the tracker is placed on screen: the box shows, and every change waits for Save.
    pub fn placing(&self) -> bool {
        self.placing.is_some()
    }

    /// The box moved on screen: the draft's spot, fractions of the box's frame, kept clear already.
    pub fn place_on_screen(&mut self, at: [f32; 2]) {
        if self.placing.is_some() {
            self.choice.tracker_at = Some(at);
        }
    }

    /// A game's start ends placing and keeps nothing, as Cancel: for the main window's tick too, which
    /// runs while the Options window is minimized and gets no pass.
    pub fn leave_placing_for(&mut self, status: Status) {
        if self.placing.is_some() && !before_game(status) {
            self.end_placing(false);
        }
    }

    /// The logs row.
    pub fn logs(&mut self) -> &mut LogsRow {
        &mut self.logs
    }

    /// Draw the window in `ui` at `now`, for the main window's `view` (the logs' state) and the last
    /// save's outcome (`save_failed`: "Couldn't save" at the logs row's left). The window's ground
    /// is the caller's. One height in every state.
    pub fn pass(&mut self, ui: &mut Ui, view: &View, save_failed: bool, now: Instant) -> Pass {
        theme::note_keyboard(ui.ctx());
        let before = self.choice;
        let was = self.placing;
        self.leave_placing_for(view.status);
        let awake = self.awake(ui, now);
        let mut action = Action::None;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let margin =
            egui::Margin { left: PAD_X as i8, right: PAD_X as i8, top: PAD_Y as i8, bottom: PAD_Y as i8 };
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            ui.set_width(COLUMN);
            let (screen, on_screen) = ui.allocate_exact_size(SCREEN, Sense::click_and_drag());
            self.move_tracker(ui, screen, &on_screen, awake);
            ui.add_space(INSIDE);
            match self.place_row(ui, view) {
                Placed::Start => {
                    self.placing = Some(before);
                    on_screen.request_focus();
                }
                Placed::Save => self.end_placing(true),
                Placed::Cancel => self.end_placing(false),
                Placed::None => {}
            }
            ui.add_space(INSIDE);
            let (size, reset) = slider(ui, "Tracker", self.choice.tracker_size, TRACKER_SIZES);
            self.choice.tracker_size = size;
            if reset {
                self.choice = self.choice.reset_tracker();
            }
            ui.add_space(BETWEEN);
            // The sample's room: its line, the gap and the card body, at 100 %.
            let (room, _) =
                ui.allocate_exact_size(vec2(COLUMN, LINE_BOX + LINE_TO_CARD + BODY), Sense::hover());
            ui.add_space(INSIDE);
            self.choice.card_look = looks(ui, self.choice.card_look);
            ui.add_space(LOOKS_TO_SIZE);
            let (size, reset) = slider(ui, "Card notes", self.choice.card_size, CARD_SIZES);
            self.choice.card_size = size;
            if reset {
                self.choice = self.choice.reset_cards();
            }
            ui.add_space(BETWEEN);
            let reset;
            (action, reset) = self.logs.draw(ui, view, save_failed, now);
            // Reset all's Yes: every option back, shown on the screen and the sample in this pass,
            // and saved by the app as any change is (`Pass.changed`).
            if reset {
                self.choice = Choice::default();
            }
            // After the logs row, whose question takes an Esc first; taken, so the window stays open.
            if self.placing.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.end_placing(false);
            }
            // Painted last, so they show this pass's changes.
            self.paint_screen(ui, screen, &on_screen);
            self.paint_sample(ui.ctx(), room);
        });
        let changed = match (was, self.placing) {
            // Placing: shown at once, sent nowhere.
            (_, Some(_)) => None,
            // Ended this pass: Save sends the draft; Cancel put back what the app has.
            (Some(from), None) => (self.choice != from).then_some(self.choice),
            (None, None) => (self.choice != before).then_some(self.choice),
        };
        Pass {
            action,
            changed,
            commands: fit(ui),
            repaint_after: self.logs.next_change(now),
            placing_changed: was.is_some() != self.placing.is_some(),
        }
    }

    /// Placing ends: with Save the draft stays, to go out in this pass's `changed`; else the options
    /// the app has come back. Place on screen takes the focus next.
    fn end_placing(&mut self, save: bool) {
        if let Some(from) = self.placing.take() {
            if !save {
                self.choice = from;
            }
            self.focus_place = true;
        }
    }

    /// The row under the screen, right-aligned, in a child of its own, so the controls after it keep
    /// their ids whichever it shows: "Place on screen" (greyed in a game), or Cancel and Save while
    /// placing. Each button has an id of its own. Gives what was pressed.
    fn place_row(&mut self, ui: &mut Ui, view: &View) -> Placed {
        let (rect, _) = ui.allocate_exact_size(vec2(COLUMN, ROW), Sense::hover());
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt("place")
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        ui.spacing_mut().item_spacing = vec2(theme::BUTTON_GAP, 0.0);
        if self.placing.is_some() {
            let room = theme::button_width(&ui, CANCEL) + theme::BUTTON_GAP + theme::button_width(&ui, SAVE);
            ui.add_space((ui.available_width() - room).max(0.0));
            let cancel = ui.push_id("cancel", |ui| theme::quiet(ui, CANCEL)).inner;
            let save = ui.push_id("save", |ui| theme::filled(ui, SAVE)).inner;
            if save.clicked() {
                Placed::Save
            } else if cancel.clicked() {
                Placed::Cancel
            } else {
                Placed::None
            }
        } else {
            ui.add_space((ui.available_width() - theme::button_width(&ui, PLACE)).max(0.0));
            let on = before_game(view.status);
            let r = ui.push_id("place", |ui| ui.add_enabled_ui(on, |ui| theme::quiet(ui, PLACE)).inner).inner;
            if std::mem::take(&mut self.focus_place) && on {
                r.request_focus();
                r.ctx.request_repaint();
            }
            if r.clicked() { Placed::Start } else { Placed::None }
        }
    }

    /// Whether a press on the screen this pass may move the tracker: the window had the focus at the
    /// last pass and has it now, and didn't come to the front this pass or `ACTIVATING` before it.
    /// So the click that brings the window forward places nothing.
    fn awake(&mut self, ui: &Ui, now: Instant) -> bool {
        let (focused, came) =
            ui.input(|i| (i.focused, i.events.iter().any(|e| matches!(e, Event::WindowFocused(true)))));
        let came = came || (focused && !self.focused);
        let awake = self.focused
            && focused
            && !came
            && self.came.is_none_or(|at| now.saturating_duration_since(at) >= ACTIVATING);
        if came {
            self.came = Some(now);
        }
        self.focused = focused;
        awake
    }

    /// The screen's input. A drag on the block moves it from where it was taken; a click elsewhere
    /// puts the block's middle there; both with the left button only. With the keyboard's focus,
    /// the arrows move it 1 %. Each lands at the nearest clear spot (`place::keep_clear`), saved as
    /// fractions of the screen. A press of any button that wasn't `awake` moves nothing until the
    /// next press.
    fn move_tracker(&mut self, ui: &Ui, screen: Rect, r: &Response, awake: bool) {
        let look = place::look_for(GAME.0, GAME.1, &self.choice);
        let drawn = look.tracker_at.unwrap_or(TODAY);
        let corner = pos2(drawn.0 as f32, drawn.1 as f32);
        let ink = place::largest(Scale::new(GAME.1, 1.0).sized(look.tracker), Some(drawn)).0;
        let px = |p: Pos2| Pos2::ZERO + (p - screen.min) / PER_PX;
        if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
            (self.live, self.grab) = (awake, None);
        }
        let mut want = None;
        if self.live {
            if r.drag_started_by(PointerButton::Primary) {
                let at = ui.input(|i| i.pointer.press_origin()).map_or(ink.center(), px);
                self.grab = Some(if ink.contains(at) { at - corner } else { ink.center() - corner });
            }
            if r.dragged_by(PointerButton::Primary)
                && let (Some(grab), Some(p)) = (self.grab, r.interact_pointer_pos())
            {
                want = Some(px(p) - grab);
            }
            // A click's pointer: Enter or Space on the focused screen has none, and places nothing.
            if r.clicked()
                && let Some(p) = r.interact_pointer_pos()
                && !ink.contains(px(p))
            {
                want = Some(px(p) - (ink.center() - corner));
            }
        }
        if r.drag_stopped() {
            self.grab = None;
        }
        if r.has_focus() {
            let arrows =
                EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, arrows));
            let n = |key: Key| ui.input(|i| i.num_presses(key)) as i32;
            let (dx, dy) = (n(Key::ArrowRight) - n(Key::ArrowLeft), n(Key::ArrowDown) - n(Key::ArrowUp));
            if (dx, dy) != (0, 0) {
                want = Some(corner + vec2((dx * NUDGE.0) as f32, (dy * NUDGE.1) as f32));
            }
        }
        // The pointer: Grabbing while it holds the block, Grab over it, a crosshair elsewhere on the
        // screen.
        let over = r.hover_pos().is_some_and(|p| ink.contains(px(p)));
        if self.live && r.is_pointer_button_down_on() && (self.grab.is_some() || over) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(if over { CursorIcon::Grab } else { CursorIcon::Crosshair });
        }
        if let Some(want) = want {
            let want = (want.x.round() as i32, want.y.round() as i32);
            let at = place::keep_clear(GAME.0, GAME.1, look.tracker, want).at;
            if at != drawn {
                self.choice.tracker_at = Some([at.0 as f32 / GAME.0 as f32, at.1 as f32 / GAME.1 as f32]);
            }
        }
    }

    /// The screen: its ground, the three card spots (the whole cards of a 1080p pick screen), and the
    /// tracker's largest shape where and as big as it's drawn now, in its own colours: a pen stroke
    /// for its title, dashes for its lines, grey squares for its items, and its shade. Clipped to the
    /// screen; the shade may run off it, as in game.
    fn paint_screen(&self, ui: &Ui, screen: Rect, r: &Response) {
        let look = place::look_for(GAME.0, GAME.1, &self.choice);
        let to = |p: Pos2| screen.min + p.to_vec2() * PER_PX;
        let on = |r: Rect| Rect::from_min_max(to(r.min), to(r.max));
        let painter = ui.painter_at(screen);
        painter.rect_filled(screen, SCREEN_CORNER, BUTTON);
        for c in geometry::click_areas(geometry::Rect { x: 0, y: 0, w: GAME.0, h: GAME.1 }, Layout::Three) {
            let spot = Rect::from_min_size(pos2(c.x as f32, c.y as f32), vec2(c.w as f32, c.h as f32));
            painter.rect_stroke(on(spot), SPOT_CORNER, Stroke::new(SPOT, DATA), StrokeKind::Inside);
        }
        let s = Scale::new(GAME.1, 1.0).sized(look.tracker);
        let p = place::combo_at(&place::LARGEST[0], 2, s, look.tracker_at);
        painter.add(Shape::mesh(combo::shade(on(p.shade))));
        let width = DASH * (look.tracker as f32 / 100.0).max(0.8);
        let dash = |r: Rect, along: f32, color: Color32| {
            let r = on(r);
            painter.line_segment(
                [r.left_center(), pos2(r.left() + along * r.width(), r.center().y)],
                Stroke::new(width, color),
            );
        };
        let title = on(p.title);
        let scale = TITLE_STROKE * title.width() / place::STROKE_BOX.x;
        let stroke_at = pos2(title.left(), title.center().y - place::STROKE_BOX.y * scale / 2.0);
        brand::pen_stroke_in(&painter, stroke_at, scale, INK);
        if let Some(r) = p.track {
            dash(r, 0.62, QUIET);
        }
        if let Some(r) = p.condition {
            dash(r, 0.55, CONDITION);
        }
        if let Some(r) = p.tip {
            dash(Rect::from_min_max(r.min, pos2(r.right(), r.center().y)), 0.92, TEXT);
            dash(Rect::from_min_max(pos2(r.left(), r.center().y), r.max), 0.70, TEXT);
        }
        for (icon, name) in p.icons.iter().zip(&p.names) {
            painter.rect_filled(on(*icon), ITEM_CORNER, ITEM);
            dash(*name, 0.6, TEXT);
        }
        if let Some(r) = p.destiny {
            dash(r, 0.3, QUIET);
        }
        theme::focus_mark(ui, r, Around::Rect(screen, SCREEN_CORNER));
    }

    /// The sample: the overlay's own paint (`overlay::paint_sample`, its line without the shade) of a
    /// 1080p screen at one point a pixel, in the chosen look and size. Two cut-outs of it, each moved
    /// into place by its layer's transform: the middle card's lower strip, its foot on `room`'s foot,
    /// on a plain card body that fades into the window's ground at its top and sides; and the line,
    /// its bottom `LINE_TO_CARD` above that body's top. So the sample stays by the looks under it,
    /// and the room a smaller card frees is above its line.
    fn paint_sample(&mut self, ctx: &Context, room: Rect) {
        let ppp = ctx.pixels_per_point();
        if self.sample.as_ref().is_none_or(|(made, _)| *made != ppp) {
            self.sample = Some((ppp, sample(ppp)));
        }
        let Some((_, game)) = &mut self.sample else { return };
        game.look =
            Look { cards: self.choice.card_size, card_look: self.choice.card_look, ..Look::default() };
        let (Some(row), Some(card)) = (game.row, game.cards.first()) else { return };
        let s = Scale::new(game.client.h, ppp).sized(self.choice.card_size);
        let m = place::card(card.frame, s);
        let cut_card = Rect::from_min_max(
            pos2(m.scrim.left() - CARD_EDGE, m.scrim.top()),
            m.scrim.max + Vec2::splat(CARD_EDGE),
        );
        let to_card = vec2(room.center().x - m.scrim.center().x, room.bottom() - m.scrim.bottom());
        let lines = place::lines(row, 1, s);
        let (top, height) = lines.rows[0];
        let cut_line = Rect::from_min_max(
            pos2(lines.center - COLUMN / 2.0, top - LINE_ABOVE),
            pos2(lines.center + COLUMN / 2.0, top + height + LINE_BELOW),
        );
        let line_bottom = room.bottom() - m.scrim.height() - LINE_TO_CARD;
        let to_line = vec2(room.center().x - lines.center, line_bottom - (top + height));
        for (name, cut, by, marks) in
            [(SAMPLE_LAYERS[0], cut_line, to_line, None), (SAMPLE_LAYERS[1], cut_card, to_card, Some(m))]
        {
            let layer = LayerId::new(Order::Middle, Id::unique(name));
            let mut painter = ctx.layer_painter(layer);
            // Its own clip, not the window's: the overlay paints at the screen's coordinates, and the
            // transform brings the cut-out into the window.
            painter.set_clip_rect(cut);
            if let Some(m) = marks {
                let corner = m.corner.round().clamp(0.0, 255.0) as u8;
                let corners = CornerRadius { nw: 0, ne: 0, sw: corner, se: corner };
                painter.rect_filled(m.scrim, corners, CARD);
                // The top's fade under the marks: the overlay's scrim is clear there.
                painter.add(Shape::mesh(fade(m.scrim, FADE, 0.0)));
            }
            overlay::paint_sample(&painter, game, &mut self.icons);
            if let Some(m) = marks {
                // The sides' over the scrim's edges, short of the marks.
                painter.add(Shape::mesh(fade(m.scrim, 0.0, SIDE_FADE)));
            }
            ctx.set_transform_layer(layer, TSTransform::from_translation(by));
        }
    }
}

/// `InnerSize` for the content's height until the window has it, as `Shell::frame` asks. Nothing
/// while minimized: the OS ignores the ask, so every pass would ask again.
fn fit(ui: &Ui) -> Vec<ViewportCommand> {
    let want = vec2(MAIN_WIDTH, ui.min_rect().max.y.ceil());
    let (inner, minimized) =
        ui.ctx().input(|i| (i.viewport().inner_rect, i.viewport().minimized == Some(true)));
    match inner {
        _ if minimized => Vec::new(),
        Some(inner) if crate::shell::fits(inner.size(), want, ui.ctx().pixels_per_point()) => Vec::new(),
        _ => vec![ViewportCommand::InnerSize(want)],
    }
}

/// The sample's overlay: a 1080p screen's three-card row at `ppp` pixels a point (so one point a
/// 1080p pixel), an A with its rate and a ✦ note on the middle card, and one line above.
fn sample(ppp: f32) -> Overlay {
    let client = geometry::Rect {
        x: 0,
        y: 0,
        w: (GAME.0 as f32 * ppp).round() as i32,
        h: (GAME.1 as f32 * ppp).round() as i32,
    };
    let frames = geometry::card_frames(client, Layout::Three);
    let (first, last) = (frames[0], frames[frames.len() - 1]);
    let card = Card {
        frame: frames[1],
        grade: Grade::Letter('A'),
        win_rate: Some(SAMPLE_RATE),
        note: Some(SAMPLE_NOTE.into()),
        destiny: vec![],
    };
    Overlay {
        client,
        cards: vec![card],
        row: Some(geometry::Rect { w: last.x + last.w - first.x, ..first }),
        under: vec![SAMPLE_LINE.into()],
        ..Overlay::default()
    }
}

/// The card body's fade into the window's ground: `BG` at its top edge and clear `top` inside it,
/// and likewise `side` inside its side edges, in vertex colours. Its foot stays. A band 0 wide has
/// no area: `paint_sample` paints the top's alone under the marks and the sides' alone over them.
fn fade(body: Rect, top: f32, side: f32) -> Mesh {
    let inner = Rect::from_min_max(
        pos2(body.left() + side, body.top() + top),
        pos2(body.right() - side, body.bottom()),
    );
    let mut mesh = Mesh::default();
    for p in [body.left_top(), body.right_top(), body.right_bottom(), body.left_bottom()] {
        mesh.colored_vertex(p, BG);
    }
    for p in [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()] {
        mesh.colored_vertex(p, Color32::TRANSPARENT);
    }
    // The top band, the left band and the right band.
    for [a, b, c] in [[0, 1, 5], [0, 5, 4], [0, 4, 7], [0, 7, 3], [1, 2, 6], [1, 6, 5]] {
        mesh.add_triangle(a, b, c);
    }
    mesh
}

/// A slider row for `value` in `range`, named `name`: the rail takes the left button over the row's
/// whole height, in `STEP`s, and with the keyboard's focus the arrows step it (Right and Up up, Left
/// and Down down). The value is written "100%", right-aligned in a cell sized for `WIDEST`; Reset is a
/// quiet button at the row's right. The new value, and whether Reset was clicked.
fn slider(ui: &mut Ui, name: &str, value: u32, (lo, hi): (u32, u32)) -> (u32, bool) {
    let (row, _) = ui.allocate_exact_size(vec2(COLUMN, ROW), Sense::hover());
    let font = fonts::ui(13.0);
    let reset_w = theme::button_width(ui, RESET);
    let cell = ui.painter().layout_no_wrap(WIDEST.into(), font.clone(), SUB).size().x;
    let value_right = row.right() - reset_w - theme::BUTTON_GAP;
    let (x0, x1) = (row.left() + RAIL_LEFT, value_right - cell - RAIL_END);
    let hit = Rect::from_min_max(pos2(x0 - KNOB, row.top()), pos2(x1 + KNOB, row.bottom()));
    let response = ui.interact(hit, ui.scope_id().with(name), Sense::click_and_drag());
    let steps = (hi - lo) / STEP;
    let mut value = value.clamp(lo, hi);
    if response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_down())
        && let Some(p) = response.interact_pointer_pos()
    {
        let f = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        value = lo + (f * steps as f32).round() as u32 * STEP;
    }
    if response.has_focus() {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let n = |key: Key| ui.input(|i| i.num_presses(key)) as i64;
        let by = n(Key::ArrowRight) + n(Key::ArrowUp) - n(Key::ArrowLeft) - n(Key::ArrowDown);
        value = (i64::from(value) + by * i64::from(STEP)).clamp(i64::from(lo), i64::from(hi)) as u32;
    }
    let mut reset_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(("reset", name))
            .max_rect(Rect::from_min_max(pos2(row.right() - reset_w, row.top()), row.max))
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    let reset = theme::quiet(&mut reset_ui, RESET).clicked();
    let painter = ui.painter();
    let mid = row.center().y;
    painter.text(pos2(row.left(), mid), Align2::LEFT_CENTER, name, font.clone(), TEXT);
    let knob = pos2(x0 + (x1 - x0) * (value - lo) as f32 / (hi - lo) as f32, mid);
    painter.line_segment([pos2(x0, mid), pos2(x1, mid)], Stroke::new(RAIL, DATA));
    painter.line_segment([pos2(x0, mid), knob], Stroke::new(RAIL, INK));
    painter.circle_filled(knob, KNOB, TEXT);
    theme::focus_mark(ui, &response, Around::Circle(knob, KNOB));
    painter.text(pos2(value_right, mid), Align2::RIGHT_CENTER, format!("{value}%"), font, SUB);
    (value, reset)
}

/// The looks row: "Red pen", "Clean", "Minimal". A click on a name, or in its 8 points either side,
/// picks it; with the keyboard's focus (one stop for the row) the arrows move the pick, Right or
/// Down to the next, Left or Up back, stopping at the ends. The chosen name is in `TEXT` with the
/// overlay's pen stroke under it; the others in `SUB`, `TEXT` under the pointer. The look picked.
fn looks(ui: &mut Ui, chosen: CardLook) -> CardLook {
    let (row, _) = ui.allocate_exact_size(vec2(COLUMN, ROW), Sense::hover());
    let font = fonts::ui(13.0);
    let id = ui.scope_id().with("looks");
    let mut x = row.left();
    let names: Vec<_> = CardLook::ALL
        .iter()
        .map(|look| {
            let galley = ui.painter().layout_no_wrap(look.name().into(), font.clone(), SUB);
            let wide = galley.size().x;
            let hit =
                Rect::from_min_max(pos2(x - LOOK_PAD, row.top()), pos2(x + wide + LOOK_PAD, row.bottom()));
            let at = pos2(x, row.center().y - galley.size().y / 2.0 - LOOK_LIFT);
            x += wide + LOOK_GAP;
            (*look, galley, at, hit)
        })
        .collect();
    let all = names.iter().fold(Rect::NOTHING, |r, n| r.union(n.3));
    let row_focus = ui.interact(all, id, Sense::FOCUSABLE);
    let (mut picked, mut hovered) = (chosen, None);
    for (look, _, _, hit) in &names {
        let r = ui.interact(*hit, id.with(look.key()), Sense::CLICK);
        if r.clicked() {
            picked = *look;
        }
        if r.hovered() {
            hovered = Some(*look);
        }
    }
    if row_focus.has_focus() {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        let n = |key: Key| ui.input(|i| i.num_presses(key)) as i64;
        let at = CardLook::ALL.iter().position(|l| *l == picked).unwrap_or(0) as i64;
        let at = at + n(Key::ArrowRight) + n(Key::ArrowDown) - n(Key::ArrowLeft) - n(Key::ArrowUp);
        picked = CardLook::ALL[at.clamp(0, CardLook::ALL.len() as i64 - 1) as usize];
    }
    for (look, galley, at, hit) in names {
        let wide = galley.size().x;
        let lit = look == picked || hovered == Some(look);
        ui.painter().galley_with_override_text_color(at, galley, if lit { TEXT } else { SUB });
        if look == picked {
            let stroke_at = pos2(at.x - 2.0, at.y + STROKE_DROP);
            brand::pen_stroke_in(ui.painter(), stroke_at, (wide + 4.0) / place::STROKE_BOX.x, INK);
            theme::focus_mark(ui, &row_focus, Around::Rect(hit, LOOK_CORNER));
        }
    }
    picked
}

/// What the logs row shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Logs {
    /// Reset all (unless a save failed), Clear logs (while the logs are on) and Open logs.
    #[default]
    Buttons,
    /// "Delete all logs?" Yes / No, after Clear logs.
    Asking,
    /// "Reset all options?" Yes / No, after Reset all.
    Resetting,
    /// "Logs cleared", for a moment after the game loop cleared them.
    Cleared,
}

/// The logs row, moved here from the main window, across passes.
#[derive(Debug)]
pub struct LogsRow {
    /// Since when it asks "Delete all logs?".
    asking: Option<Instant>,
    /// Since when it asks "Reset all options?".
    resetting: Option<Instant>,
    /// The game loop's clear count at the last pass (`View::cleared`), and when it last went up.
    cleared: (u32, Option<Instant>),
    /// What the row showed at the last pass, and since when.
    shown: (Logs, Option<Instant>),
    /// Where the keyboard's focus goes at the next pass: No when a question shows, the button that
    /// asked it when it ends, the buttons again after "Logs cleared", the next button when a failed
    /// save takes Reset all away, and Open logs when the logs going off take Clear logs away.
    focus: Option<Logs>,
    /// One of the row's controls had the keyboard's focus at the last pass.
    held: bool,
    /// The last question it asked (`Asking` or `Resetting`): when it ends, the focus goes back to
    /// the button that asked it.
    asked: Logs,
    /// Reset all's id, once drawn: a failed save that takes it away while it holds the keyboard's
    /// focus hands the focus on to the next button.
    reset_id: Option<egui::Id>,
    /// Clear logs' id, once drawn: the logs going off while it holds the keyboard's focus hand the
    /// focus on to Open logs, its right neighbour.
    clear_id: Option<egui::Id>,
}

impl LogsRow {
    /// The row for the game loop's clear count in `view`: a clear before the window opened isn't
    /// news.
    pub fn new(view: &View) -> LogsRow {
        LogsRow {
            asking: None,
            resetting: None,
            cleared: (view.cleared, None),
            shown: (Logs::Buttons, None),
            focus: None,
            held: false,
            asked: Logs::Asking,
            reset_id: None,
            clear_id: None,
        }
    }

    /// Ask "Delete all logs?" from `now`, as Clear logs does.
    pub fn ask(&mut self, now: Instant) {
        self.asking = Some(now);
    }

    /// What the row shows at `now`:
    /// - asking, for up to `ASK_FOR` after Clear logs, and never while the logs are off;
    /// - asking "Reset all options?", for up to `ASK_FOR` after Reset all;
    /// - "Logs cleared", for `CLEARED_FOR` after the game loop's count goes up;
    /// - otherwise the buttons.
    ///
    /// A change is stamped `now`, and the row settles from then.
    fn row(&mut self, view: &View, now: Instant) -> Logs {
        if view.cleared != self.cleared.0 {
            self.cleared = (view.cleared, Some(now));
        }
        let over = |at: Option<Instant>| at.is_some_and(|at| now.saturating_duration_since(at) >= ASK_FOR);
        if over(self.asking) || !view.logs_on {
            self.asking = None;
        }
        if over(self.resetting) {
            self.resetting = None;
        }
        let row = if self.asking.is_some() {
            Logs::Asking
        } else if self.resetting.is_some() {
            Logs::Resetting
        } else if self.cleared.1.is_some_and(|at| now.saturating_duration_since(at) < CLEARED_FOR) {
            Logs::Cleared
        } else {
            Logs::Buttons
        };
        if row != self.shown.0 {
            self.focus = match row {
                Logs::Asking | Logs::Resetting => {
                    self.asked = row;
                    Some(row)
                }
                Logs::Buttons if self.held => Some(Logs::Buttons),
                _ => None,
            };
            self.shown = (row, Some(now));
        }
        row
    }

    /// Whether the row has settled at `now`: `SETTLE_FOR` since it last changed.
    fn settled(&self, now: Instant) -> bool {
        self.shown.1.is_none_or(|at| now.saturating_duration_since(at) >= SETTLE_FOR)
    }

    /// How long until the row changes by itself: the question's end, or "Logs cleared"'s.
    fn next_change(&self, now: Instant) -> Option<Duration> {
        [
            self.asking.map(|at| at + ASK_FOR),
            self.resetting.map(|at| at + ASK_FOR),
            self.cleared.1.map(|at| at + CLEARED_FOR),
        ]
        .into_iter()
        .flatten()
        .filter(|end| *end > now)
        .min()
        .map(|end| end - now)
    }

    /// Give `r` the keyboard's focus if it's where the focus goes (`to`); whether it has it.
    fn take_focus(&mut self, r: &Response, to: Logs) -> bool {
        if self.focus == Some(to) {
            r.request_focus();
            self.focus = None;
            // Its ring shows from the next pass.
            r.ctx.request_repaint();
        }
        r.has_focus()
    }

    /// The question `ask`, Yes and No, right-aligned in the row `rect`, under ids of their own, so a
    /// press or the focus never carries from a button of another row. The focus goes to No when the
    /// question comes (`at`). Esc is its No, and is taken. Gives the answer (clicks once the row has
    /// `settled`, Esc at once) and whether one of its buttons holds the focus.
    fn question(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        ask: &str,
        at: Logs,
        settled: bool,
    ) -> (Option<bool>, bool) {
        let (mut answer, mut held) = (None, false);
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            (answer, held) = (Some(false), true);
        }
        let wide = ui.painter().layout_no_wrap(ask.into(), fonts::ui(13.0), SUB).size().x;
        let room =
            wide + theme::button_width(ui, "Yes") + theme::button_width(ui, "No") + 2.0 * theme::BUTTON_GAP;
        ui.add_space((rect.width() - room).max(0.0));
        let salt = if at == Logs::Resetting { "resetting" } else { "asking" };
        ui.push_id(salt, |ui| {
            ui.add(egui::Label::new(RichText::new(ask).font(fonts::ui(13.0)).color(TEXT)).selectable(false));
            let yes = theme::filled(ui, "Yes");
            let no = theme::quiet(ui, "No");
            held |= yes.has_focus() | self.take_focus(&no, at);
            if settled && yes.clicked() {
                answer = Some(true);
            }
            if settled && no.clicked() {
                answer = Some(false);
            }
        });
        (answer, held)
    }

    /// The row in `ui` at `now`, right-aligned on the column, with "Couldn't save" at its left after
    /// a failed save, and Reset all there otherwise. Its controls ignore clicks, Enter and Space
    /// until it has settled. Esc while it asks is its No, and is taken, so it never closes the
    /// window. Gives the action for the app, and whether Reset all's question had a Yes.
    fn draw(&mut self, ui: &mut Ui, view: &View, save_failed: bool, now: Instant) -> (Action, bool) {
        let row = self.row(view, now);
        let (rect, _) = ui.allocate_exact_size(vec2(COLUMN, ROW), Sense::hover());
        let font = fonts::ui(13.0);
        if save_failed {
            ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, SAVE_FAILED, font.clone(), INK);
        }
        let settled = self.settled(now);
        let mut ui = ui.new_child(
            UiBuilder::new()
                .id_salt("logs")
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        ui.spacing_mut().item_spacing = vec2(theme::BUTTON_GAP, 0.0);
        let words = |ui: &mut Ui, text: &str, color: Color32| {
            ui.add(
                egui::Label::new(RichText::new(text).font(fonts::ui(13.0)).color(color)).selectable(false),
            );
        };
        let wide =
            |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.into(), fonts::ui(13.0), SUB).size().x;
        let (mut action, mut answer, mut reset, mut held) = (Action::None, None, None, false);
        match row {
            Logs::Buttons => {
                // Reset all at the row's left, where "Couldn't save" stands while a save fails. Its id
                // is skipped then, so Clear logs and Open logs keep theirs, and the focus with them.
                if save_failed {
                    ui.skip_ahead_auto_ids(1);
                    // Gone while it holds the focus (egui drops a vanished control's focus only at the
                    // pass's end): the focus goes on to the next button.
                    if self.reset_id.is_some_and(|id| ui.memory(|m| m.has_focus(id))) {
                        self.focus = Some(Logs::Buttons);
                    }
                } else {
                    let r = theme::quiet(&mut ui, RESET_ALL);
                    held |= if self.asked == Logs::Resetting {
                        self.take_focus(&r, Logs::Buttons)
                    } else {
                        r.has_focus()
                    };
                    if r.clicked() && settled {
                        self.resetting = Some(now);
                    }
                    self.reset_id = Some(r.id);
                }
                let clear = view.logs_on;
                let room = theme::button_width(&ui, OPEN)
                    + if clear { theme::button_width(&ui, CLEAR) + theme::BUTTON_GAP } else { 0.0 };
                ui.add_space((ui.available_width() - room).max(0.0));
                // Where the focus comes back to Clear logs (Open logs with the logs off): after its
                // question or "Logs cleared", and whenever Reset all isn't there to take it.
                let back = self.asked != Logs::Resetting || save_failed;
                let mut hand_on = false;
                if clear {
                    let r = theme::quiet(&mut ui, CLEAR);
                    held |= if back { self.take_focus(&r, Logs::Buttons) } else { r.has_focus() };
                    if r.clicked() && settled {
                        self.asking = Some(now);
                    }
                    self.clear_id = Some(r.id);
                } else {
                    // Clear logs' id is skipped while the logs are off, so Open logs keeps its own,
                    // and the focus with it, as the logs come on or go off.
                    ui.skip_ahead_auto_ids(1);
                    // Gone while it holds the focus (egui drops a vanished control's focus only at the
                    // pass's end): Open logs takes it now, whatever button a question gave it back to.
                    if self.clear_id.is_some_and(|id| ui.memory(|m| m.has_focus(id))) {
                        self.focus = Some(Logs::Buttons);
                        hand_on = true;
                    }
                }
                let r = theme::filled(&mut ui, OPEN);
                held |= if hand_on || (!clear && back) {
                    self.take_focus(&r, Logs::Buttons)
                } else {
                    r.has_focus()
                };
                if r.clicked() && settled {
                    action = Action::OpenLogs;
                }
            }
            Logs::Asking => (answer, held) = self.question(&mut ui, rect, ASK, Logs::Asking, settled),
            Logs::Resetting => {
                (reset, held) = self.question(&mut ui, rect, RESET_ASK, Logs::Resetting, settled);
            }
            Logs::Cleared => {
                ui.add_space((rect.width() - wide(&ui, CLEARED) - theme::BUTTON_PAD.x).max(0.0));
                words(&mut ui, CLEARED, SUB);
                // The focus comes back to the buttons only if nothing else took it meanwhile. egui
                // drops a vanished control's focus at the end of the pass, so on this row's first
                // pass the button that left still holds it.
                held = self.held && ui.memory(|m| m.focused().is_none_or(|id| m.had_focus_last_frame(id)));
            }
        }
        match answer {
            Some(true) => (self.asking, action) = (None, Action::ClearYes),
            Some(false) => self.asking = None,
            None => {}
        }
        if reset.is_some() {
            self.resetting = None;
        }
        self.held = held;
        // A change made here is stamped now: the row settles from this pass.
        self.row(view, now);
        (action, reset == Some(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::UiFaces;
    use augur_core::game::Status;
    use egui::epaint::TextShape;
    use egui::{PointerButton, RawInput, ViewportId};

    fn view() -> View {
        View {
            status: Status::LeagueOpen,
            champion: None,
            data: "Patch 16.24 · 255 play styles".into(),
            logs_on: true,
            cleared: 0,
            reading_off: false,
            old_launcher: false,
        }
    }

    /// A 1080p pixel of the screen picture, in the window.
    fn on_screen(x: f32, y: f32) -> Pos2 {
        pos2(PAD_X, PAD_Y) + vec2(x, y) * PER_PX
    }

    fn moved(at: Pos2) -> Event {
        Event::PointerMoved(at)
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        button_of(PointerButton::Primary, at, pressed)
    }

    fn button_of(button: PointerButton, at: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE }
    }

    fn key(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    /// The colour a text shape is drawn in.
    fn color_of(t: &TextShape) -> Color32 {
        t.override_text_color.unwrap_or_else(|| match t.galley.job.sections.first().map(|s| s.format.color) {
            Some(c) if c != Color32::PLACEHOLDER => c,
            _ => t.fallback_color,
        })
    }

    fn flatten(shape: &Shape, out: &mut Vec<Shape>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
            s => out.push(s.clone()),
        }
    }

    /// What one pass gave.
    struct Painted {
        pass: Pass,
        /// Every shape it painted, its layer's transform applied.
        shapes: Vec<Shape>,
        cursor: CursorIcon,
        /// How many textures it made.
        textures: usize,
    }

    impl Painted {
        /// Every text: its string, where its glyphs are, and its colour.
        fn texts(&self) -> Vec<(String, Rect, Color32)> {
            self.shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::Text(t) => Some((
                        t.galley.text().to_string(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                        color_of(t),
                    )),
                    _ => None,
                })
                .collect()
        }

        fn has(&self, text: &str) -> bool {
            self.texts().iter().any(|(t, ..)| t == text)
        }

        /// Where `text` is: its first copy.
        fn text(&self, text: &str) -> Rect {
            self.texts().into_iter().find(|(t, ..)| t == text).unwrap_or_else(|| panic!("{text} is drawn")).1
        }

        /// Every copy of `text`, top to bottom.
        fn all(&self, text: &str) -> Vec<Rect> {
            let mut all: Vec<Rect> =
                self.texts().into_iter().filter(|(t, ..)| t == text).map(|(_, r, _)| r).collect();
            all.sort_by(|a, b| a.top().total_cmp(&b.top()));
            all
        }

        /// The keyboard's ring: its rect, or its circle's bounds.
        fn ring(&self) -> Option<Rect> {
            self.shapes.iter().find_map(|s| match s {
                Shape::Rect(r) if r.stroke.width == theme::FOCUS_WIDTH && r.stroke.color == TEXT => {
                    Some(r.rect)
                }
                Shape::Circle(c) if c.stroke.width == theme::FOCUS_WIDTH && c.stroke.color == TEXT => {
                    Some(Rect::from_center_size(c.center, Vec2::splat(2.0 * c.radius)))
                }
                _ => None,
            })
        }

        /// The sliders' rails, top to bottom: their left end, their right end and their height.
        fn rails(&self) -> Vec<(f32, f32, f32)> {
            let mut rails: Vec<(f32, f32, f32)> = self
                .shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::LineSegment { points, stroke } if stroke.color == DATA && stroke.width == RAIL => {
                        Some((points[0].x, points[1].x, points[0].y))
                    }
                    _ => None,
                })
                .collect();
            rails.sort_by(|a, b| a.2.total_cmp(&b.2));
            rails
        }

        /// The sliders' knobs, top to bottom.
        fn knobs(&self) -> Vec<Pos2> {
            let mut knobs: Vec<Pos2> = self
                .shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::Circle(c) if c.fill == TEXT && c.radius == KNOB => Some(c.center),
                    _ => None,
                })
                .collect();
            knobs.sort_by(|a, b| a.y.total_cmp(&b.y));
            knobs
        }

        /// Every rect filled in `color`.
        fn fills(&self, color: Color32) -> Vec<Rect> {
            self.shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::Rect(r) if r.fill == color => Some(r.rect),
                    _ => None,
                })
                .collect()
        }

        /// Every mesh: its bounds, and whether a vertex of it is in the red ink.
        fn meshes(&self) -> Vec<(Rect, bool)> {
            self.shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::Mesh(m) => Some((m.calc_bounds(), m.vertices.iter().any(|v| v.color == INK))),
                    _ => None,
                })
                .collect()
        }

        /// The size the pass asked the window for.
        fn asked(&self) -> Option<Vec2> {
            self.pass.commands.iter().find_map(|c| match c {
                ViewportCommand::InnerSize(s) => Some(*s),
                _ => None,
            })
        }
    }

    /// The Options window on a headless context, with Augur's fonts (egui's own in place of Segoe
    /// UI). Each pass is given its time, in ms from `start`.
    struct Window {
        ctx: Context,
        options: Options,
        view: View,
        save_failed: bool,
        ppp: f32,
        /// The window has the focus (`RawInput::focused`).
        focused: bool,
        /// The window's inner rect, as Windows says it.
        inner: Option<Rect>,
        /// Windows says the window is minimized.
        minimized: bool,
        start: Instant,
    }

    impl Window {
        fn new(choice: Choice) -> Window {
            let ctx = Context::default();
            fonts::install(&ctx, UiFaces::default());
            let view = view();
            Window {
                ctx,
                options: Options::new(choice, &view),
                view,
                save_failed: false,
                ppp: 1.0,
                focused: true,
                inner: None,
                minimized: false,
                start: Instant::now(),
            }
        }

        fn run(&mut self, ms: u64, events: Vec<Event>) -> Painted {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 700.0))),
                focused: self.focused,
                events,
                ..Default::default()
            };
            let vp = input.viewports.entry(ViewportId::ROOT).or_default();
            vp.native_pixels_per_point = Some(self.ppp);
            vp.inner_rect = self.inner;
            vp.minimized = Some(self.minimized);
            let now = self.start + Duration::from_millis(ms);
            let (options, view, save_failed) = (&mut self.options, &self.view, self.save_failed);
            let mut pass = None;
            let mut out = self.ctx.run_ui(input, |ui| pass = Some(options.pass(ui, view, save_failed, now)));
            let textures = out.textures_delta.set.len();
            out.textures_delta.clear();
            // What shows: a shape outside its clip rect is cut away when it's drawn. Each of the
            // sample's two paints holds the other cut-out's marks too, moved off the window.
            let mut shapes = Vec::new();
            out.shapes
                .iter()
                .filter(|c| c.clip_rect.intersects(c.shape.visual_bounding_rect()))
                .for_each(|c| flatten(&c.shape, &mut shapes));
            Painted {
                pass: pass.expect("the pass ran"),
                shapes,
                cursor: out.platform_output.cursor_icon,
                textures,
            }
        }

        fn idle(&mut self, ms: u64) -> Painted {
            self.run(ms, Vec::new())
        }

        /// The pointer arriving at `at`, a press there and its release, each in a pass of its own
        /// at `ms`: the release's pass. egui hits a press against the widgets of the pass before
        /// it, so on a fresh window the first pass lays them out.
        fn click(&mut self, ms: u64, at: Pos2) -> Painted {
            self.click_with(PointerButton::Primary, ms, at)
        }

        /// `click` with the mouse's `b` button.
        fn click_with(&mut self, b: PointerButton, ms: u64, at: Pos2) -> Painted {
            self.run(ms, vec![moved(at)]);
            self.run(ms, vec![button_of(b, at, true)]);
            self.run(ms, vec![button_of(b, at, false)])
        }

        /// A click on the text `label`, where a pass at `ms` draws it.
        fn click_on(&mut self, ms: u64, label: &str) -> Painted {
            let at = self.idle(ms).text(label).center();
            self.click(ms, at)
        }

        /// The pointer arriving at the first of `path` and a press there (each in a pass of its own,
        /// as `click`), a pass at each of the rest, then the release at the last: the release's pass.
        fn drag(&mut self, ms: u64, path: &[Pos2]) -> Painted {
            self.drag_with(PointerButton::Primary, ms, path)
        }

        /// `drag` with the mouse's `b` button.
        fn drag_with(&mut self, b: PointerButton, ms: u64, path: &[Pos2]) -> Painted {
            self.run(ms, vec![moved(path[0])]);
            self.run(ms, vec![button_of(b, path[0], true)]);
            for p in &path[1..] {
                self.run(ms, vec![moved(*p)]);
            }
            self.run(ms, vec![button_of(b, path[path.len() - 1], false)])
        }

        /// `k` pressed at `ms`, then a pass with nothing, so a control the key focused takes its
        /// arrows from then on: both passes.
        fn key(&mut self, ms: u64, k: Key) -> (Painted, Painted) {
            let pressed = self.run(ms, vec![key(k)]);
            (pressed, self.idle(ms))
        }

        /// The tracker's spot as drawn: `place::look_for` at 1920 × 1080.
        fn drawn(&self) -> (i32, i32) {
            place::look_for(GAME.0, GAME.1, &self.options.choice()).tracker_at.unwrap_or(TODAY)
        }
    }

    #[test]
    fn the_window_is_one_column_and_every_right_edge_ends_at_360() {
        let mut w = Window::new(Choice::default());
        let p = w.idle(0);
        let grounds = p.fills(BUTTON);
        assert!(
            grounds.contains(&Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN)),
            "the screen: {grounds:?}"
        );
        for name in ["Tracker", "Card notes"] {
            assert!((p.text(name).left() - PAD_X).abs() <= 0.5, "{name} at the column's left");
        }
        let ends = |p: &Painted, label: &str| p.all(label).iter().map(|r| r.right()).collect::<Vec<f32>>();
        for (label, n) in [("Reset", 2), (OPEN, 1)] {
            let rights = ends(&p, label);
            assert_eq!(rights.len(), n, "{label}");
            assert!(rights.iter().all(|r| (r - 360.0).abs() <= 1.0), "{label} ends at 360: {rights:?}");
        }
        w.click_on(0, CLEAR);
        let asking = w.idle(0);
        let no = ends(&asking, "No");
        assert_eq!(no.len(), 1, "No is drawn once: {:?}", asking.texts());
        assert!((no[0] - 360.0).abs() <= 1.0, "No ends at 360 too: {no:?}");
        let mut w = Window::new(Choice::default());
        w.click_on(0, RESET_ALL);
        let resetting = w.idle(0);
        let no = ends(&resetting, "No");
        assert_eq!(no.len(), 1, "No is drawn once: {:?}", resetting.texts());
        assert!((no[0] - 360.0).abs() <= 1.0, "Reset all's No ends at 360 too: {no:?}");
    }

    #[test]
    fn it_keeps_one_height_in_every_state_and_fits_a_1080p_screen_at_150_percent() {
        let moved = Choice { tracker_at: Some([0.854, 0.22]), ..Choice::default() };
        let mut heights = Vec::new();
        let height = |w: &mut Window| w.idle(0).asked().expect("it asks for its size").y;
        for ppp in [1.0, 1.5, 2.0] {
            let mut choices = vec![
                Choice::default(),
                moved,
                Choice { tracker_size: TRACKER_SIZES.1, ..Choice::default() },
                Choice { card_size: CARD_SIZES.0, ..Choice::default() },
            ];
            choices.extend(CardLook::ALL.map(|card_look| Choice { card_look, ..Choice::default() }));
            for choice in choices {
                heights.push(height(&mut Window { ppp, ..Window::new(choice) }));
            }
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.click_on(0, CLEAR);
            assert!(w.idle(0).has(ASK));
            heights.push(height(&mut w));
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.click_on(0, RESET_ALL);
            assert!(w.idle(0).has(RESET_ASK));
            heights.push(height(&mut w));
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.view.cleared = 1;
            assert!(w.idle(0).has(CLEARED));
            heights.push(height(&mut w));
            heights.push(height(&mut Window { ppp, save_failed: true, ..Window::new(Choice::default()) }));
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.view.logs_on = false;
            heights.push(height(&mut w));
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.click_on(0, PLACE);
            assert!(w.options.placing());
            heights.push(height(&mut w));
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            w.view.status = Status::InGame;
            heights.push(height(&mut w));
        }
        assert!(heights.windows(2).all(|h| h[0] == h[1]), "one height: {heights:?}");
        assert_eq!(heights[0], FIRST_SIZE.y, "the window is made at its content's height");
        // With a 32-point title bar, at 150 % on a 1080p screen whose taskbar leaves 1008 pixels.
        assert!((heights[0] + 32.0) * 1.5 <= 1008.0, "{heights:?}");
        // Once the window has that size, the pass asks nothing.
        let mut w = Window::new(Choice::default());
        w.inner = Some(Rect::from_min_size(pos2(760.0, 200.0), vec2(MAIN_WIDTH, heights[0])));
        assert!(w.idle(0).pass.commands.is_empty());
    }

    #[test]
    fn minimized_it_asks_no_size_and_restored_it_asks_again() {
        // Windows ignores a size asked of a minimized window: asking would mean asking every pass.
        let mut w = Window { minimized: true, ..Window::new(Choice::default()) };
        assert!(w.idle(0).pass.commands.is_empty());
        w.minimized = false;
        assert!(w.idle(0).asked().is_some(), "restored, it asks for its size");
    }

    #[test]
    fn a_drag_on_the_tracker_moves_it_from_where_it_was_taken() {
        let taken = on_screen(150.0, 420.0);
        let by = vec2(20.0, 10.0);
        let mut w = Window::new(Choice::default());
        assert_eq!(w.drawn(), TODAY);
        // 20 × 10 points is 111.6 × 55.8 pixels: the column from (34, 360) to (146, 416), clear of the
        // cards.
        w.drag(0, &[taken, taken + by]);
        assert_eq!(w.drawn(), (146, 416));
        assert_eq!(w.options.choice().tracker_at, Some([146.0 / 1920.0, 416.0 / 1080.0]));
        // The drag's first move moves it by as much, and out and back puts it where it started. (The
        // pointer arrives first: egui hits the press against that pass's widgets.)
        let mut w = Window::new(Choice::default());
        w.run(0, vec![moved(taken)]);
        w.run(0, vec![button(taken, true)]);
        let first = w.run(0, vec![moved(taken + by)]);
        assert_eq!(w.drawn(), (146, 416), "no jump");
        assert!(first.pass.changed.is_some(), "said in that pass");
        w.run(0, vec![moved(taken)]);
        w.run(0, vec![button(taken, false)]);
        assert_eq!(w.drawn(), TODAY);
    }

    #[test]
    fn a_drag_into_a_card_stops_at_its_edge() {
        let taken = on_screen(150.0, 420.0);
        let mut w = Window::new(Choice::default());
        // 30 points right is 167 pixels: the block would reach into the left card, so it stops where
        // its clear room ends, on its own line (x 156 at 1080p).
        w.drag(0, &[taken, taken + vec2(30.0, 0.0)]);
        let at = w.drawn();
        assert_eq!(at, place::keep_clear(GAME.0, GAME.1, 100, (TODAY.0 + 167, TODAY.1)).at);
        assert_eq!(at.1, TODAY.1, "on its own line: {at:?}");
        let clear = |x: i32| {
            place::keep_clear(GAME.0, GAME.1, 100, (x, at.1)) == place::Clear { at: (x, at.1), clear: true }
        };
        assert!(at.0 > TODAY.0 && clear(at.0) && !clear(at.0 + 1), "at the card's edge: {at:?}");
        assert_eq!(w.options.choice().tracker_at, Some([at.0 as f32 / 1920.0, at.1 as f32 / 1080.0]));
    }

    #[test]
    fn a_click_off_the_tracker_puts_its_middle_there_but_never_on_a_card() {
        let clear = |at| place::keep_clear(GAME.0, GAME.1, 100, at) == place::Clear { at, clear: true };
        let mut w = Window::new(Choice::default());
        // Right of the cards, which end at 1488: its column stops at the nearest clear spot.
        w.click(0, on_screen(1700.0, 400.0));
        let at = w.drawn();
        assert!(at.0 >= 1488 && clear(at), "{at:?}");
        // On the middle card: the nearest clear place, below the cards.
        w.click(0, on_screen(960.0, 450.0));
        let at = w.drawn();
        assert!(at.1 >= 707 && clear(at), "{at:?}");
        // A click on the block itself moves nothing.
        let ink = place::largest(Scale::new(GAME.1, 1.0), Some(at)).0;
        w.click(0, on_screen(ink.center().x, ink.center().y));
        assert_eq!(w.drawn(), at);
    }

    #[test]
    fn a_click_in_clear_room_puts_the_block_s_middle_at_the_pointer() {
        let mut w = Window::new(Choice::default());
        // Left of the cards and below the block, with room for all of it.
        let at = pos2(240.0, 800.0);
        w.click(0, on_screen(at.x, at.y));
        assert!(place::keep_clear(GAME.0, GAME.1, 100, w.drawn()).clear, "{:?}", w.drawn());
        let middle = place::largest(Scale::new(GAME.1, 1.0), Some(w.drawn())).0.center();
        assert!((middle - at).abs().max_elem() <= 1.0, "its middle {middle:?}, the pointer {at:?}");
    }

    #[test]
    fn a_drag_that_starts_off_the_block_puts_its_middle_under_the_pointer_and_follows_it() {
        let start = pos2(240.0, 950.0);
        let ink = place::largest(Scale::new(GAME.1, 1.0), Some(TODAY)).0;
        assert!(!ink.contains(start), "off the block: {ink:?}");
        let mut w = Window::new(Choice::default());
        w.run(0, vec![moved(on_screen(start.x, start.y))]);
        w.run(0, vec![button(on_screen(start.x, start.y), true)]);
        for at in [pos2(250.0, 820.0), pos2(200.0, 740.0)] {
            w.run(0, vec![moved(on_screen(at.x, at.y))]);
            let middle = place::largest(Scale::new(GAME.1, 1.0), Some(w.drawn())).0.center();
            assert!((middle - at).abs().max_elem() <= 1.0, "its middle {middle:?}, the pointer {at:?}");
        }
        w.run(0, vec![button(on_screen(200.0, 740.0), false)]);
        assert!(place::keep_clear(GAME.0, GAME.1, 100, w.drawn()).clear, "{:?}", w.drawn());
    }

    #[test]
    fn the_arrows_move_it_1_percent_and_keep_its_ink_on_the_screen() {
        let mut w = Window::new(Choice::default());
        let (_, focused) = w.key(0, Key::Tab);
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN);
        assert_eq!(focused.ring(), Some(screen.expand(theme::FOCUS_GAP)), "Tab reaches the screen first");
        w.key(0, Key::ArrowDown);
        assert_eq!(w.drawn(), (34, 371));
        w.key(0, Key::ArrowRight);
        assert_eq!(w.drawn(), (53, 371));
        for _ in 0..5 {
            w.key(0, Key::ArrowLeft);
        }
        let at = w.drawn();
        assert_eq!(at, (27, 371), "stopped at the screen's left edge");
        let ink = place::largest(Scale::new(GAME.1, 1.0), Some(at)).0;
        assert!((0.0..1.0).contains(&ink.left()), "{ink:?}");
        assert_eq!(w.idle(0).ring(), Some(screen.expand(theme::FOCUS_GAP)), "the arrows kept the focus");
    }

    #[test]
    fn the_press_that_brings_the_window_forward_moves_nothing() {
        let off = on_screen(1700.0, 400.0);
        let taken = on_screen(150.0, 420.0);
        // The focus and the press in one pass: neither a click nor a drag moves it. (Not `click` or
        // `drag`: their pointer arrives a pass before the press.)
        let mut w = Window::new(Choice::default());
        w.focused = false;
        w.idle(0);
        w.focused = true;
        w.run(0, vec![moved(off), button(off, true)]);
        w.run(0, vec![button(off, false)]);
        assert_eq!(w.options.choice(), Choice::default(), "a click");
        w.focused = false;
        w.idle(1000);
        w.focused = true;
        let to = taken + vec2(20.0, 10.0);
        w.run(1000, vec![moved(taken), button(taken, true)]);
        w.run(1000, vec![moved(to)]);
        w.run(1000, vec![button(to, false)]);
        assert_eq!(w.options.choice(), Choice::default(), "a drag");
        // In front, the next press does.
        w.click(2000, off);
        assert_ne!(w.drawn(), TODAY);
        // The focus a pass before the press: not within 100 ms of it, but after that.
        let mut w = Window::new(Choice::default());
        w.focused = false;
        w.idle(0);
        w.focused = true;
        w.run(0, vec![Event::WindowFocused(true)]);
        w.click(10, off);
        assert_eq!(w.options.choice(), Choice::default(), "10 ms after");
        w.click(300, off);
        assert_ne!(w.drawn(), TODAY, "300 ms after");
        // The sliders take it, as Windows apps' controls do.
        let mut w = Window::new(Choice::default());
        let (_, right, y) = w.idle(0).rails()[0];
        w.focused = false;
        w.idle(0);
        w.focused = true;
        w.click(0, pos2(right, y));
        assert_eq!(w.options.choice().tracker_size, TRACKER_SIZES.1);
    }

    #[test]
    fn the_right_or_middle_button_never_moves_the_tracker() {
        let block = on_screen(150.0, 420.0);
        for b in [PointerButton::Secondary, PointerButton::Middle] {
            let mut w = Window::new(Choice::default());
            // A left click on the block, in front: it moves nothing, and the screen's last press
            // was live.
            w.click(0, block);
            assert_eq!(w.options.choice(), Choice::default());
            w.drag_with(b, 0, &[block, block + vec2(20.0, 10.0)]);
            assert_eq!(w.options.choice(), Choice::default(), "{b:?}: a drag on the block");
            w.click_with(b, 0, on_screen(1700.0, 400.0));
            assert_eq!(w.options.choice(), Choice::default(), "{b:?}: a click off it");
        }
    }

    #[test]
    fn the_right_or_middle_button_sets_no_slider() {
        for b in [PointerButton::Secondary, PointerButton::Middle] {
            let mut w = Window::new(Choice::default());
            let rails = w.idle(0).rails();
            assert_eq!(rails.len(), 2, "{rails:?}");
            for (x0, x1, y) in rails {
                w.click_with(b, 0, pos2(x1, y));
                w.click_with(b, 0, pos2(x0, y));
                w.drag_with(b, 0, &[pos2(x0, y), pos2(x1, y)]);
            }
            assert_eq!(w.options.choice(), Choice::default(), "{b:?}");
        }
    }

    #[test]
    fn a_right_or_middle_press_that_brings_the_window_forward_lets_no_drag_move_it() {
        let block = on_screen(150.0, 420.0);
        let to = block + vec2(20.0, 10.0);
        for b in [PointerButton::Secondary, PointerButton::Middle] {
            // After a live left click, the window goes behind; the press that brings it back, then
            // a drag in that press.
            let mut w = Window::new(Choice::default());
            w.click(0, block);
            w.focused = false;
            w.idle(1000);
            w.focused = true;
            w.run(1000, vec![moved(block), button_of(b, block, true)]);
            w.run(1000, vec![moved(to)]);
            w.run(1000, vec![button_of(b, to, false)]);
            assert_eq!(w.options.choice(), Choice::default(), "{b:?}: its own drag");
            // A live left press, still held as the window goes behind: the press that brings it
            // back ends it, so the left's drag moves nothing.
            let mut w = Window::new(Choice::default());
            w.run(0, vec![moved(block)]);
            w.run(0, vec![button(block, true)]);
            w.focused = false;
            w.idle(1000);
            w.focused = true;
            w.run(1000, vec![button_of(b, block, true)]);
            w.run(1000, vec![moved(to)]);
            w.run(1000, vec![button_of(b, to, false), button(to, false)]);
            assert_eq!(w.options.choice(), Choice::default(), "{b:?}: the left's drag");
        }
    }

    #[test]
    fn the_pointer_shows_what_a_press_on_the_screen_does() {
        let mut w = Window::new(Choice::default());
        let block = on_screen(150.0, 420.0);
        // egui hits the pointer against the last pass's widgets: a pass to lay them out first.
        w.idle(0);
        assert_eq!(w.run(0, vec![moved(block)]).cursor, CursorIcon::Grab);
        assert_eq!(w.run(0, vec![moved(on_screen(1700.0, 400.0))]).cursor, CursorIcon::Crosshair);
        w.run(0, vec![moved(block), button(block, true)]);
        let to = block + vec2(20.0, 10.0);
        assert_eq!(w.run(0, vec![moved(to)]).cursor, CursorIcon::Grabbing);
        w.run(0, vec![button(to, false)]);
        // Over the sample, which takes no input.
        assert_eq!(w.run(0, vec![moved(pos2(200.0, 400.0))]).cursor, CursorIcon::Default);
    }

    #[test]
    fn a_size_change_never_moves_the_saved_spot() {
        let spot = Some([0.02, 0.4]);
        let mut w = Window::new(Choice { tracker_at: spot, ..Choice::default() });
        let (_, right, y) = w.idle(0).rails()[0];
        w.click(0, pos2(right, y));
        assert_eq!(
            w.options.choice(),
            Choice { tracker_size: TRACKER_SIZES.1, tracker_at: spot, ..Choice::default() }
        );
        // Drawn kept clear at 145 %: its items left of the cards, which start at 432.
        let items = w.idle(0).fills(ITEM);
        assert_eq!(items.len(), 4, "{items:?}");
        assert!(items.iter().all(|r| r.right() < on_screen(432.0, 0.0).x), "{items:?}");
        assert!(place::keep_clear(GAME.0, GAME.1, TRACKER_SIZES.1, w.drawn()).clear);
    }

    #[test]
    fn the_sliders_take_a_press_a_drag_and_the_arrows_in_5_percent_steps() {
        let mut w = Window::new(Choice::default());
        let p = w.idle(0);
        let rails = p.rails();
        assert_eq!(rails.len(), 2, "{rails:?}");
        let (x0, x1, y) = rails[0];
        // 100 % of 75–145 % is 5 steps of 14 along.
        assert!((p.knobs()[0].x - (x0 + (x1 - x0) * 5.0 / 14.0)).abs() < 0.01);
        let step = (x1 - x0) / 14.0;
        let size = |w: &Window| w.options.choice().tracker_size;
        // A press anywhere in the row's 30 points takes the nearest step.
        w.click(0, pos2(x1 - step / 4.0, y + 12.0));
        assert_eq!(size(&w), 145);
        w.click(0, pos2(x0, y - 12.0));
        assert_eq!(size(&w), 75);
        w.drag(0, &[pos2(x0, y), pos2(x0 + 4.0 * step, y), pos2(x0 + 7.0 * step, y)]);
        assert_eq!(size(&w), 110);
        // The arrows, once Tab has it: Right and Up step up, Left and Down down; the ends stop it.
        w.key(0, Key::Tab);
        w.key(0, Key::Tab);
        w.key(0, Key::Tab);
        for (k, want) in
            [(Key::ArrowRight, 115), (Key::ArrowUp, 120), (Key::ArrowLeft, 115), (Key::ArrowDown, 110)]
        {
            w.key(0, k);
            assert_eq!(size(&w), want, "{k:?}");
        }
        for _ in 0..10 {
            w.key(0, Key::ArrowLeft);
        }
        assert_eq!(size(&w), 75);
        // The card notes': 65–100 %, 7 steps.
        let (c0, c1, cy) = rails[1];
        w.click(0, pos2(c0, cy));
        assert_eq!(w.options.choice().card_size, 65);
        w.click(0, pos2(c0 + (c1 - c0) * 3.0 / 7.0, cy));
        assert_eq!(w.options.choice().card_size, 80);
    }

    #[test]
    fn the_value_is_written_100_percent_right_aligned_in_one_cell() {
        let p = Window::new(Choice::default()).idle(0);
        let values = p.all("100%");
        assert_eq!(values.len(), 2, "no space before the %: {:?}", p.texts());
        assert!((values[0].right() - values[1].right()).abs() <= 0.5);
        let p = Window::new(Choice { tracker_size: 75, ..Choice::default() }).idle(0);
        assert!((p.text("75%").right() - p.text("100%").right()).abs() <= 0.5, "right-aligned");
        // The cell is the widest value's, so both rails end alike.
        let rails = p.rails();
        assert_eq!(rails[0].1, rails[1].1);
    }

    #[test]
    fn each_reset_resets_its_own_group() {
        let set = Choice {
            tracker_size: 120,
            tracker_at: Some([0.5, 0.8]),
            card_size: 80,
            card_look: CardLook::Clean,
        };
        let mut w = Window::new(set);
        let resets = w.idle(0).all("Reset");
        let p = w.click(0, resets[0].center());
        assert_eq!(w.options.choice(), Choice { tracker_size: 100, tracker_at: None, ..set });
        assert_eq!(p.pass.changed, Some(w.options.choice()));
        let mut w = Window::new(set);
        w.click(0, resets[1].center());
        assert_eq!(w.options.choice(), Choice { card_size: 100, card_look: CardLook::RedPen, ..set });
    }

    #[test]
    fn the_chosen_look_is_bright_with_the_pen_stroke_under_it() {
        for chosen in CardLook::ALL {
            let p = Window::new(Choice { card_look: chosen, ..Choice::default() }).idle(0);
            let names: Vec<(String, Rect, Color32)> =
                p.texts().into_iter().filter(|(t, ..)| CardLook::ALL.iter().any(|l| l.name() == t)).collect();
            assert_eq!(names.len(), 3, "{names:?}");
            for (name, _, color) in &names {
                let want = if name == chosen.name() { TEXT } else { SUB };
                assert_eq!(*color, want, "{name}, with {chosen:?} chosen");
            }
            let row = names.iter().fold(Rect::NOTHING, |r, n| r.union(n.1));
            let strokes: Vec<Rect> = p
                .meshes()
                .into_iter()
                .filter(|(b, ink)| *ink && b.top() >= row.top() && b.top() <= row.bottom() + 12.0)
                .map(|(b, _)| b)
                .collect();
            assert_eq!(strokes.len(), 1, "{chosen:?}: {strokes:?}");
            let under = p.text(chosen.name());
            assert!(
                strokes[0].center().x > under.left() && strokes[0].center().x < under.right(),
                "under {chosen:?}: {strokes:?}, {under:?}"
            );
            assert!(strokes[0].top() > under.center().y, "below its middle");
        }
    }

    #[test]
    fn a_click_or_the_arrows_pick_a_look() {
        let mut w = Window::new(Choice::default());
        let p = w.click_on(0, "Minimal");
        assert_eq!(p.pass.changed.map(|c| c.card_look), Some(CardLook::Minimal));
        // The 8 points beside a name are that name's.
        let red = w.idle(0).text("Red pen");
        w.click(0, pos2(red.left() - 6.0, red.center().y));
        assert_eq!(w.options.choice().card_look, CardLook::RedPen);
        for _ in 0..5 {
            w.key(0, Key::Tab);
        }
        let ring = w.idle(0).ring().expect("the looks' ring");
        assert!(ring.contains(red.center()), "around the chosen: {ring:?}");
        for (k, want) in [
            (Key::ArrowRight, CardLook::Clean),
            (Key::ArrowRight, CardLook::Minimal),
            (Key::ArrowRight, CardLook::Minimal),
            (Key::ArrowLeft, CardLook::Clean),
        ] {
            w.key(0, k);
            assert_eq!(w.options.choice().card_look, want, "{k:?}");
        }
    }

    #[test]
    fn the_sample_is_the_overlay_s_own_paint_its_line_without_its_shade() {
        let line_top = PAD_Y + SCREEN.y + 2.0 * (INSIDE + ROW) + BETWEEN;
        let line = Rect::from_min_size(pos2(PAD_X, line_top), vec2(COLUMN, LINE_BOX));
        let body = Rect::from_min_size(pos2(PAD_X, line.bottom() + LINE_TO_CARD), vec2(COLUMN, BODY));
        // The body is the scrim's own rect at 100 %.
        let frames = geometry::card_frames(geometry::Rect { x: 0, y: 0, w: 1920, h: 1080 }, Layout::Three);
        let scrim = place::card(frames[1], Scale::new(1080, 1.0)).scrim;
        assert_eq!(scrim.height(), BODY);
        for ppp in [1.0, 1.5, 2.0] {
            let p = Window { ppp, ..Window::new(Choice::default()) }.idle(0);
            let copies = p.all(SAMPLE_LINE);
            assert!(!copies.is_empty(), "at {ppp}: the line");
            for r in &copies {
                assert!(line.expand2(vec2(0.0, LINE_BELOW)).contains_rect(*r), "at {ppp}: {r:?} in {line:?}");
                assert!((r.center().x - line.center().x).abs() <= 3.0, "at {ppp}: centred");
            }
            let meshes = p.meshes();
            assert!(meshes.iter().all(|(m, _)| !m.intersects(line)), "at {ppp}: no shade behind the line");
            let card = p.fills(CARD);
            assert_eq!(card.len(), 1, "at {ppp}: {card:?}");
            let card = card[0];
            assert!(
                (card.width() - scrim.width()).abs() <= 1.0
                    && (card.center().x - body.center().x).abs() <= 0.5,
                "at {ppp}: one point a 1080p pixel, centred: {card:?}"
            );
            assert!(
                (card.bottom() - body.bottom()).abs() <= 0.5 && (card.height() - BODY).abs() <= 1.0,
                "at {ppp}: on the body's foot: {card:?}"
            );
            assert!(body.contains_rect(p.text("52.6%")), "at {ppp}: the rate on the card");
        }
    }

    #[test]
    fn the_sample_follows_the_card_notes_size_and_look() {
        let sample = |choice: Choice| {
            let p = Window::new(choice).idle(0);
            (p.text("52.6%"), p.fills(CARD)[0], p.text(SAMPLE_LINE))
        };
        let (big, card, line) = sample(Choice::default());
        let (small, small_card, small_line) = sample(Choice { card_size: 65, ..Choice::default() });
        let k = small.height() / big.height();
        assert!((0.6..0.7).contains(&k), "at 65 %: {k}");
        // By the looks under it: the body keeps its foot, and the line comes down with the body's
        // top, so the room a smaller card frees is above the line.
        assert!(
            (small_card.bottom() - card.bottom()).abs() < 1e-3,
            "the body keeps its foot: {small_card:?}"
        );
        assert!(small_card.height() < card.height());
        assert!(
            small_line.top() > line.top() && small_line.bottom() < small_card.top(),
            "the line over the body's top: {small_line:?}, {small_card:?}"
        );
        // Each look paints its own sample.
        let marks = |card_look| {
            let p = Window::new(Choice { card_look, ..Choice::default() }).idle(0);
            p.texts()
                .into_iter()
                .filter(|(_, r, _)| card.contains(r.center()))
                .map(|(t, r, _)| (t, (r.height() * 10.0).round() as i32))
                .collect::<Vec<_>>()
        };
        let [red, clean, minimal] = CardLook::ALL.map(marks);
        assert!(red != clean && clean != minimal && red != minimal, "{red:?} / {clean:?} / {minimal:?}");
    }

    #[test]
    fn the_sample_s_fade_never_covers_its_marks() {
        // The fade at the body's top goes under the overlay's marks (its scrim is clear there); the
        // fade at its sides goes over the scrim's edges and stops short of every mark.
        let is_fade = |s: &Shape| match s {
            Shape::Mesh(m) => {
                m.vertices.iter().any(|v| v.color == BG)
                    && m.vertices.iter().all(|v| v.color == BG || v.color == Color32::TRANSPARENT)
            }
            _ => false,
        };
        for card_look in CardLook::ALL {
            for card_size in [CARD_SIZES.0, CARD_SIZES.1] {
                let at = format!("{card_look:?} at {card_size} %");
                let p = Window::new(Choice { card_size, card_look, ..Choice::default() }).idle(0);
                let card = p.fills(CARD)[0];
                let fades: Vec<usize> = (0..p.shapes.len()).filter(|i| is_fade(&p.shapes[*i])).collect();
                assert_eq!(fades.len(), 2, "{at}: the top's and the sides'");
                let sides = [
                    Rect::from_min_max(card.left_top(), pos2(card.left() + SIDE_FADE, card.bottom())),
                    Rect::from_min_max(pos2(card.right() - SIDE_FADE, card.top()), card.right_bottom()),
                ];
                // The marks on the card: every text, and the pen stroke's ink.
                let marks: Vec<(usize, Rect)> = p
                    .shapes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| match s {
                        Shape::Text(t) => Some((i, t.galley.rect.translate(t.pos.to_vec2()))),
                        Shape::Mesh(m) if m.vertices.iter().any(|v| v.color == INK) => {
                            Some((i, m.calc_bounds()))
                        }
                        _ => None,
                    })
                    .filter(|(_, r)| card.intersects(*r))
                    .collect();
                assert!(marks.len() > 1, "{at}: {marks:?}");
                for (i, r) in marks {
                    assert!(
                        fades[0] < i && i < fades[1],
                        "{at}: the top's fade under {r:?}, the sides' over it"
                    );
                    assert!(sides.iter().all(|s| !s.intersects(r)), "{at}: {r:?} meets the sides' fade");
                }
            }
        }
    }

    #[test]
    fn tab_goes_from_the_screen_to_open_logs_with_a_ring_for_the_keyboard_only() {
        let mut w = Window::new(Choice::default());
        let p = w.idle(0);
        assert!(p.ring().is_none(), "no ring before a key");
        let (knobs, resets) = (p.knobs(), p.all("Reset"));
        let rings: Vec<Rect> =
            (0..11).map(|_| w.key(0, Key::Tab).1.ring().expect("a ring after each Tab")).collect();
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN);
        assert_eq!(rings[0], screen.expand(theme::FOCUS_GAP), "the screen");
        assert!(rings[1].contains(p.text(PLACE).center()), "Place on screen");
        assert!(rings[2].center().distance(knobs[0]) < 0.01, "the tracker's knob");
        assert!(rings[3].contains(resets[0].center()), "its Reset");
        assert!(rings[4].contains(p.text("Red pen").center()), "the looks, at the chosen one");
        assert!(rings[5].center().distance(knobs[1]) < 0.01, "the card notes' knob");
        assert!(rings[6].contains(resets[1].center()), "its Reset");
        assert!(rings[7].contains(p.text(RESET_ALL).center()), "Reset all");
        assert!(rings[8].contains(p.text(CLEAR).center()), "Clear logs");
        assert!(rings[9].contains(p.text(OPEN).center()), "Open logs");
        assert_eq!(rings[10], rings[0], "and round again");
        // A press of the pointer takes the ring away.
        w.click(0, pos2(4.0, 4.0));
        assert!(w.idle(0).ring().is_none());
    }

    #[test]
    fn clear_logs_asks_first_and_the_buttons_come_back_after_five_seconds() {
        let mut w = Window::new(Choice::default());
        let rest = w.idle(0).asked();
        let p = w.click_on(0, CLEAR);
        assert_eq!(p.pass.action, Action::None);
        assert_eq!(p.pass.repaint_after, Some(ASK_FOR), "drawn again when the asking ends");
        let asking = w.idle(0);
        assert!(asking.has(ASK) && asking.has("Yes") && asking.has("No") && !asking.has(CLEAR));
        assert_eq!(asking.asked(), rest, "the window keeps its size");
        assert_eq!(w.idle(1000).pass.repaint_after, Some(Duration::from_secs(4)));
        assert!(w.idle(4999).has("Yes"));
        let back = w.idle(5000);
        assert!(back.has(CLEAR) && !back.has(ASK), "back after 5 s");
        assert_eq!(back.pass.repaint_after, None);
    }

    #[test]
    fn no_or_esc_answers_no_and_only_an_esc_while_it_asks_is_taken() {
        let mut w = Window::new(Choice::default());
        w.click_on(0, CLEAR);
        assert_eq!(w.click_on(1000, "No").pass.action, Action::None);
        assert!(w.idle(1000).has(CLEAR));
        w.click_on(2000, CLEAR);
        w.run(3000, vec![key(Key::Escape)]);
        assert!(!w.ctx.input(|i| i.key_pressed(Key::Escape)), "taken as the No");
        assert!(w.idle(3000).has(CLEAR));
        // With nothing asked, the Esc is left for the window's life: it closes, as its × does.
        w.run(4000, vec![key(Key::Escape)]);
        assert!(w.ctx.input(|i| i.key_pressed(Key::Escape)));
        assert_eq!(w.options.choice(), Choice::default());
    }

    #[test]
    fn esc_answers_no_at_once_before_the_row_settles() {
        let mut w = Window::new(Choice::default());
        w.click_on(0, CLEAR);
        // 100 ms after the question came, a click or Enter waits for the settle; Esc, the safe answer,
        // doesn't.
        assert_eq!(w.run(100, vec![key(Key::Escape)]).pass.action, Action::None);
        assert!(!w.ctx.input(|i| i.key_pressed(Key::Escape)), "taken as the No");
        let back = w.idle(100);
        assert!(back.has(CLEAR) && !back.has(ASK), "the buttons are back");
    }

    #[test]
    fn yes_is_the_pass_s_action_and_logs_cleared_shows_once_the_count_goes_up() {
        let mut w = Window::new(Choice::default());
        let rest = w.idle(0).asked();
        w.click_on(0, CLEAR);
        assert_eq!(w.click_on(1000, "Yes").pass.action, Action::ClearYes);
        // Until the game loop has cleared them, the buttons.
        assert!(w.idle(1100).has(CLEAR));
        w.view.cleared = 1;
        let cleared = w.idle(1300);
        assert!(cleared.has(CLEARED) && !cleared.has(CLEAR), "{:?}", cleared.texts());
        assert_eq!(cleared.asked(), rest, "the window keeps its size");
        assert_eq!(w.idle(2300).pass.repaint_after, Some(Duration::from_secs(1)), "drawn again when it ends");
        assert!(w.idle(3300).has(CLEAR));
    }

    #[test]
    fn a_double_click_never_says_yes_and_the_row_settles_after_every_change() {
        for ppp in [1.0, 1.5, 2.0] {
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            let at = w.idle(0).text(CLEAR).center();
            w.click(0, at);
            // The double click's second click, on whatever came under it.
            assert_eq!(w.click(200, at).pass.action, Action::None, "at {ppp}");
            assert!(w.idle(200).has(ASK), "at {ppp}: still asking");
            let yes = w.idle(300).text("Yes").center();
            assert_eq!(w.click(300, yes).pass.action, Action::None, "at {ppp}: Yes waits for the settle");
            assert_eq!(w.click(600, yes).pass.action, Action::ClearYes, "at {ppp}");
            // The buttons came back at 600: a click there at 700 does nothing.
            assert_eq!(w.click(700, yes).pass.action, Action::None, "at {ppp}");
            assert!(!w.idle(700).has(ASK), "at {ppp}");
        }
    }

    /// Every option off its default.
    fn messy() -> Choice {
        Choice { tracker_size: 130, tracker_at: Some([0.6, 0.7]), card_size: 80, card_look: CardLook::Clean }
    }

    #[test]
    fn reset_all_asks_first_and_its_yes_puts_every_option_back() {
        let mut w = Window::new(messy());
        let rest = w.idle(0).asked();
        let p = w.click_on(0, RESET_ALL);
        assert_eq!((p.pass.action, p.pass.changed), (Action::None, None));
        assert_eq!(p.pass.repaint_after, Some(ASK_FOR), "drawn again when the asking ends");
        let asking = w.idle(0);
        assert!(asking.has(RESET_ASK) && asking.has("Yes") && asking.has("No"), "{:?}", asking.texts());
        assert!(!asking.has(RESET_ALL) && !asking.has(CLEAR) && !asking.has(OPEN));
        assert_eq!(asking.asked(), rest, "the window keeps its size");
        let yes = w.click_on(1000, "Yes");
        assert_eq!(yes.pass.action, Action::None, "nothing for the app but the change");
        assert_eq!(yes.pass.changed, Some(Choice::default()));
        assert_eq!(w.options.choice(), Choice::default());
        // The screen and the sample, painted after the foot row, show the defaults in the pass of
        // the Yes itself; the looks and the sliders, painted before it, at the next pass.
        let fresh = Window::new(Choice::default()).idle(1000);
        let looks = fresh.text("Red pen").top();
        let above =
            |p: &Painted| p.meshes().into_iter().filter(|(r, _)| r.bottom() < looks).collect::<Vec<_>>();
        assert_eq!(above(&yes), above(&fresh), "the screen and the sample");
        let back = w.idle(1000);
        assert_eq!(back.meshes(), fresh.meshes(), "the looks, next pass");
        assert_eq!(back.knobs(), fresh.knobs(), "the sizes, next pass");
        assert!(back.has(RESET_ALL) && back.has(CLEAR) && !back.has(RESET_ASK));
        assert_eq!(w.drawn(), TODAY, "the tracker at today's spot");
    }

    #[test]
    fn no_esc_or_five_seconds_keep_every_option_and_a_double_click_never_says_yes() {
        let mut w = Window::new(messy());
        w.click_on(0, RESET_ALL);
        assert_eq!(w.click_on(1000, "No").pass.changed, None);
        w.click_on(2000, RESET_ALL);
        w.run(3000, vec![key(Key::Escape)]);
        assert!(!w.ctx.input(|i| i.key_pressed(Key::Escape)), "taken as the No");
        w.click_on(4000, RESET_ALL);
        assert!(w.idle(8999).has(RESET_ASK));
        assert!(w.idle(9000).has(RESET_ALL), "back after 5 s");
        assert_eq!(w.options.choice(), messy());
        for ppp in [1.0, 1.5, 2.0] {
            let mut w = Window { ppp, ..Window::new(messy()) };
            let at = w.idle(0).text(RESET_ALL).center();
            w.click(0, at);
            let yes = w.idle(200).text("Yes").center();
            assert_eq!(w.click(200, yes).pass.changed, None, "at {ppp}: Yes waits for the settle");
            assert_eq!(w.click(600, yes).pass.changed, Some(Choice::default()), "at {ppp}");
        }
    }

    #[test]
    fn reset_all_waits_for_the_row_to_settle_after_a_no() {
        let mut w = Window::new(messy());
        w.click_on(0, RESET_ALL);
        w.click_on(1000, "No");
        // The buttons came back at 1000: a click on Reset all at 1200 does nothing.
        w.click_on(1200, RESET_ALL);
        assert!(!w.idle(1200).has(RESET_ASK), "the buttons settle too");
        w.click_on(1600, RESET_ALL);
        assert!(w.idle(1600).has(RESET_ASK));
    }

    #[test]
    fn reset_all_sits_at_the_foot_row_s_left_and_couldn_t_save_takes_its_place() {
        for ppp in [1.0, 1.5, 2.0] {
            let mut w = Window { ppp, ..Window::new(messy()) };
            let p = w.idle(0);
            assert!((p.text(RESET_ALL).left() - (PAD_X + theme::BUTTON_PAD.x)).abs() <= 1.0, "at {ppp}");
            let row = p.text(OPEN).center().y;
            // The foot row's words in one state: apart from each other, and inside the column.
            let apart = |p: &Painted, state: &str| {
                let mut words: Vec<Rect> = (p.texts().into_iter().map(|(_, r, _)| r))
                    .filter(|r| (r.center().y - row).abs() < ROW / 2.0)
                    .collect();
                words.sort_by(|a, b| a.left().total_cmp(&b.left()));
                assert!(words.len() >= 2, "at {ppp}, {state}: {:?}", p.texts());
                for pair in words.windows(2) {
                    assert!(pair[0].right() < pair[1].left(), "at {ppp}, {state}: {pair:?}");
                }
                assert!(
                    words.iter().all(|r| r.left() >= PAD_X - 0.5 && r.right() <= 360.5),
                    "at {ppp}, {state}"
                );
            };
            apart(&p, "the buttons");
            w.click_on(0, RESET_ALL);
            apart(&w.idle(0), "asking to reset");
            w.save_failed = true;
            apart(&w.idle(100), "asking to reset, a save failed");
            let failed = w.idle(6000);
            assert!(failed.has(SAVE_FAILED) && !failed.has(RESET_ALL), "at {ppp}: {:?}", failed.texts());
            apart(&failed, "the buttons, a save failed");
            // The question ran out at 5000, but the row changed at the 6000 pass, so it settles at 6500.
            w.click_on(6600, CLEAR);
            let clearing = w.idle(6600);
            assert!(clearing.has(ASK), "at {ppp}: {:?}", clearing.texts());
            apart(&clearing, "asking to clear, a save failed");
        }
    }

    #[test]
    fn a_save_failing_while_reset_all_asks_still_resets_on_yes() {
        let mut w = Window::new(messy());
        w.click_on(0, RESET_ALL);
        w.save_failed = true;
        let yes = w.click_on(1000, "Yes");
        assert_eq!(yes.pass.changed, Some(Choice::default()));
        let after = w.idle(1000);
        assert!(after.has(SAVE_FAILED) && !after.has(RESET_ALL), "{:?}", after.texts());
    }

    #[test]
    fn reset_all_s_question_takes_the_focus_to_no_and_gives_it_back_to_reset_all() {
        let mut w = Window::new(messy());
        // Tab to Reset all: the screen, Place on screen, the knob, Reset, the looks, the knob, Reset,
        // Reset all.
        for _ in 0..8 {
            w.key(0, Key::Tab);
        }
        let reset = w.idle(0).text(RESET_ALL);
        assert!(w.idle(0).ring().is_some_and(|r| r.contains(reset.center())), "Tab reaches Reset all");
        w.key(0, Key::Enter);
        let asking = w.idle(0);
        assert!(
            asking.ring().is_some_and(|r| r.contains(asking.text("No").center())),
            "the focus goes to No"
        );
        w.key(600, Key::Enter);
        let back = w.idle(600);
        assert!(back.ring().is_some_and(|r| r.contains(back.text(RESET_ALL).center())), "back on Reset all");
        assert_eq!(w.options.choice(), messy(), "No kept them");
    }

    #[test]
    fn a_failed_save_takes_reset_all_away_and_the_focus_stays_on_clear_logs() {
        let mut w = Window::new(messy());
        for _ in 0..9 {
            w.key(0, Key::Tab);
        }
        let clear = w.idle(0).text(CLEAR);
        assert!(w.idle(0).ring().is_some_and(|r| r.contains(clear.center())), "Tab reaches Clear logs");
        w.save_failed = true;
        let failed = w.idle(100);
        assert!(!failed.has(RESET_ALL));
        assert!(
            failed.ring().is_some_and(|r| r.contains(failed.text(CLEAR).center())),
            "still on Clear logs"
        );
    }

    #[test]
    fn after_both_questions_the_focus_goes_back_to_the_button_that_asked_the_last_one() {
        let mut w = Window::new(messy());
        for _ in 0..8 {
            w.key(0, Key::Tab);
        }
        w.key(0, Key::Enter);
        w.key(600, Key::Enter);
        let back = w.idle(600);
        assert!(back.ring().is_some_and(|r| r.contains(back.text(RESET_ALL).center())), "No: Reset all");
        w.key(600, Key::Tab);
        w.key(1200, Key::Enter);
        assert!(w.idle(1200).has(ASK));
        w.key(1800, Key::Enter);
        let back = w.idle(1800);
        assert!(back.ring().is_some_and(|r| r.contains(back.text(CLEAR).center())), "No: Clear logs");
    }

    #[test]
    fn a_question_that_runs_out_gives_the_focus_back_and_to_clear_logs_while_a_save_fails() {
        for failed in [false, true] {
            let mut w = Window::new(messy());
            for _ in 0..8 {
                w.key(0, Key::Tab);
            }
            w.key(0, Key::Enter);
            assert!(w.idle(0).has(RESET_ASK));
            w.save_failed = failed;
            w.idle(5000);
            let back = w.idle(5100);
            let to = if failed { CLEAR } else { RESET_ALL };
            assert!(
                back.ring().is_some_and(|r| r.contains(back.text(to).center())),
                "{to}: {:?}",
                back.ring()
            );
        }
    }

    #[test]
    fn a_failed_save_while_reset_all_holds_the_focus_moves_it_on() {
        for logs_on in [true, false] {
            let mut w = Window::new(messy());
            w.view.logs_on = logs_on;
            for _ in 0..8 {
                w.key(0, Key::Tab);
            }
            let p = w.idle(0);
            assert!(p.ring().is_some_and(|r| r.contains(p.text(RESET_ALL).center())), "logs on: {logs_on}");
            w.save_failed = true;
            w.idle(100);
            let moved = w.idle(200);
            let to = if logs_on { CLEAR } else { OPEN };
            assert!(
                moved.ring().is_some_and(|r| r.contains(moved.text(to).center())),
                "{to}: {:?}",
                moved.ring()
            );
        }
    }

    /// The keyboard's ring is on `label`.
    fn ring_on(p: &Painted, label: &str) -> bool {
        p.ring().is_some_and(|r| r.contains(p.text(label).center()))
    }

    #[test]
    fn open_logs_keeps_the_focus_when_the_logs_come_on_or_go_off() {
        // The logs off (augur.log couldn't be made at startup), Open logs focused; a game's start
        // turns them on, and Clear logs comes in at its left.
        let mut w = Window::new(Choice::default());
        w.view.logs_on = false;
        for _ in 0..9 {
            w.key(0, Key::Tab);
        }
        assert!(ring_on(&w.idle(0), OPEN), "Tab reaches Open logs");
        w.view.logs_on = true;
        w.idle(100);
        let p = w.idle(200);
        assert!(p.has(CLEAR) && ring_on(&p, OPEN), "Open logs keeps it as the logs come on: {:?}", p.ring());
        // And off again: Clear logs goes, and Open logs still has it.
        w.view.logs_on = false;
        w.idle(300);
        let p = w.idle(400);
        assert!(!p.has(CLEAR) && ring_on(&p, OPEN), "and as they go off: {:?}", p.ring());
    }

    #[test]
    fn clear_logs_going_while_it_holds_the_focus_hands_it_to_open_logs() {
        // Straight from Tab, and after Reset all's question, whose end handed the focus back to
        // Reset all, at the row's left.
        for after_reset in [false, true] {
            let mut w = Window::new(Choice::default());
            if after_reset {
                for _ in 0..8 {
                    w.key(0, Key::Tab);
                }
                w.key(0, Key::Enter);
                assert!(w.idle(0).has(RESET_ASK), "Reset all asks");
                w.key(600, Key::Enter);
                let p = w.idle(600);
                assert!(!p.has(RESET_ASK) && ring_on(&p, RESET_ALL), "No: back on Reset all");
                w.key(1200, Key::Tab);
            } else {
                for _ in 0..9 {
                    w.key(0, Key::Tab);
                }
            }
            assert!(ring_on(&w.idle(1200), CLEAR), "Clear logs has it (after Reset all: {after_reset})");
            w.view.logs_on = false;
            w.idle(1300);
            let p = w.idle(1400);
            assert!(ring_on(&p, OPEN), "Open logs took it (after Reset all: {after_reset}): {:?}", p.ring());
            // The logs back on: it stays there.
            w.view.logs_on = true;
            w.idle(1500);
            let p = w.idle(1600);
            assert!(ring_on(&p, OPEN), "and keeps it (after Reset all: {after_reset}): {:?}", p.ring());
        }
    }

    #[test]
    fn the_logs_going_off_leave_a_focus_outside_the_row_where_it_is() {
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN).expand(theme::FOCUS_GAP);
        // The logs on (Clear logs is drawn, never focused), the first Tab on the screen, then the
        // logs off.
        let mut w = Window::new(Choice::default());
        assert_eq!(w.key(0, Key::Tab).1.ring(), Some(screen), "the first Tab: the screen");
        w.view.logs_on = false;
        w.idle(100);
        assert_eq!(w.idle(200).ring(), Some(screen), "the screen keeps it");
        // Round the window with the logs off: Open logs is the 7th Tab from the screen, and the next
        // goes round to the screen, not back to Open logs.
        for _ in 0..8 {
            w.key(300, Key::Tab);
        }
        assert!(ring_on(&w.idle(300), OPEN), "Tab reaches Open logs");
        w.key(400, Key::Tab);
        w.idle(500);
        assert_eq!(w.idle(600).ring(), Some(screen), "and goes round to the screen");
    }

    #[test]
    fn a_question_that_runs_out_while_a_save_fails_leaves_the_focus_where_the_keyboard_took_it() {
        let mut w = Window::new(messy());
        for _ in 0..8 {
            w.key(0, Key::Tab);
        }
        w.key(0, Key::Enter);
        w.idle(0);
        // From No, round to the screen.
        w.key(100, Key::Tab);
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN).expand(theme::FOCUS_GAP);
        assert_eq!(w.idle(100).ring(), Some(screen));
        w.save_failed = true;
        w.idle(5000);
        assert_eq!(w.idle(5100).ring(), Some(screen), "the question's end takes nothing from the screen");
    }

    #[test]
    fn enter_and_space_wait_for_the_settle_and_the_focus_follows_the_question() {
        let mut w = Window::new(Choice::default());
        let clear = w.idle(0).text(CLEAR);
        for _ in 0..9 {
            w.key(0, Key::Tab);
        }
        assert!(w.idle(0).ring().is_some_and(|r| r.contains(clear.center())), "Tab reaches Clear logs");
        w.key(0, Key::Enter);
        let asking = w.idle(0);
        assert!(asking.has(ASK));
        assert!(
            asking.ring().is_some_and(|r| r.contains(asking.text("No").center())),
            "the focus went to No"
        );
        for (ms, k) in [(100, Key::Enter), (200, Key::Space)] {
            w.key(ms, k);
            assert!(w.idle(ms).has(ASK), "{k:?} at {ms} ms waits for the settle");
        }
        w.key(600, Key::Enter);
        let back = w.idle(600);
        assert!(back.has(CLEAR) && !back.has(ASK), "No");
        assert!(back.ring().is_some_and(|r| r.contains(clear.center())), "the focus is back on Clear logs");
        w.key(700, Key::Enter);
        assert!(!w.idle(700).has(ASK), "the buttons settle too");
        w.key(1200, Key::Enter);
        assert!(w.idle(1200).has(ASK));
        // After the pointer's click the focus moves to No too, but no ring shows.
        let mut w = Window::new(Choice::default());
        w.click_on(0, CLEAR);
        let p = w.idle(0);
        assert!(p.ring().is_none() && w.ctx.memory(|m| m.focused().is_some()));
    }

    #[test]
    fn after_logs_cleared_the_focus_comes_back_to_clear_logs_unless_it_moved() {
        let shift_tab = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        };
        // From Clear logs, with the keyboard: Enter asks (the focus goes to No), Shift+Tab goes back
        // to Yes, Enter once the row has settled says it, and the game loop clears the logs.
        let clear_with_the_keyboard = |w: &mut Window, ms: u64, cleared: u32| {
            w.key(ms, Key::Enter);
            w.run(ms + 600, vec![shift_tab.clone()]);
            w.idle(ms + 600);
            assert_eq!(w.key(ms + 600, Key::Enter).0.pass.action, Action::ClearYes, "from {ms}");
            w.view.cleared = cleared;
            assert!(w.idle(ms + 700).has(CLEARED), "from {ms}");
        };
        let mut w = Window::new(Choice::default());
        let clear = w.idle(0).text(CLEAR);
        for _ in 0..9 {
            w.key(0, Key::Tab);
        }
        clear_with_the_keyboard(&mut w, 0, 1);
        w.idle(1700);
        assert!(w.idle(2700).has(CLEAR), "the buttons are back");
        let back = w.idle(2700);
        assert!(back.ring().is_some_and(|r| r.contains(clear.center())), "the focus is back on Clear logs");
        // A Tab while it says "Logs cleared" moves the focus, and the buttons' return leaves it there.
        clear_with_the_keyboard(&mut w, 3300, 2);
        w.key(4500, Key::Tab);
        w.idle(6000);
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN);
        assert_eq!(w.idle(6000).ring(), Some(screen.expand(theme::FOCUS_GAP)), "the Tab's screen keeps it");
    }

    #[test]
    fn with_the_logs_off_there_is_nothing_to_clear_or_ask() {
        let mut w = Window::new(Choice::default());
        w.view.logs_on = false;
        let p = w.idle(0);
        assert!(!p.has(CLEAR) && p.has(OPEN));
        assert!((p.text(OPEN).right() - 360.0).abs() <= 1.0);
        let mut w = Window::new(Choice::default());
        w.click_on(0, CLEAR);
        w.view.logs_on = false;
        let p = w.idle(100);
        assert!(!p.has(ASK) && !p.has(CLEAR), "the asking ends");
    }

    #[test]
    fn a_clear_before_the_window_opened_isn_t_news() {
        let mut view = view();
        view.cleared = 3;
        let mut w = Window {
            options: Options::new(Choice::default(), &view),
            view,
            ..Window::new(Choice::default())
        };
        assert!(!w.idle(0).has(CLEARED));
        w.view.cleared = 4;
        assert!(w.idle(100).has(CLEARED));
    }

    #[test]
    fn couldn_t_save_sits_at_the_row_s_left_only_after_a_failed_save() {
        let words = [CLEAR, OPEN, ASK, "Yes", "No", CLEARED];
        for ppp in [1.0, 1.5, 2.0] {
            let mut w = Window { ppp, ..Window::new(Choice::default()) };
            assert!(!w.idle(0).has(SAVE_FAILED), "at {ppp}: not before a save fails");
            w.save_failed = true;
            let mut rows = vec![w.idle(0)];
            w.click_on(0, CLEAR);
            rows.push(w.idle(0));
            let mut cleared = Window { ppp, save_failed: true, ..Window::new(Choice::default()) };
            cleared.view.cleared = 1;
            rows.push(cleared.idle(0));
            for (p, row) in rows.iter().zip(["the buttons", "asking", "cleared"]) {
                let at = format!("at {ppp}, {row}");
                let (_, line, color) = p
                    .texts()
                    .into_iter()
                    .find(|(t, ..)| t == SAVE_FAILED)
                    .unwrap_or_else(|| panic!("{at}: the line"));
                assert_eq!(color, INK, "{at}");
                assert!((line.left() - PAD_X).abs() <= 0.5, "{at}: at the column's left");
                let controls = p
                    .texts()
                    .into_iter()
                    .filter(|(t, ..)| words.contains(&t.as_str()))
                    .fold(Rect::NOTHING, |r, (_, t, _)| r.union(t));
                assert!((line.center().y - controls.center().y).abs() <= 1.0, "{at}: on the row's line");
                assert!(
                    line.right() + theme::BUTTON_PAD.x <= controls.left() - theme::BUTTON_PAD.x,
                    "{at}: {line:?} reaches {controls:?}"
                );
            }
        }
    }

    #[test]
    fn open_logs_is_the_pass_s_action() {
        let mut w = Window::new(Choice::default());
        assert_eq!(w.click_on(0, OPEN).pass.action, Action::OpenLogs);
        assert_eq!(w.idle(0).pass.action, Action::None);
    }

    #[test]
    fn a_thousand_passes_stay_flat() {
        fn send<T: Send>(_: &T) {}
        let mut w = Window::new(Choice::default());
        // The app keeps it behind a lock the window's pass takes.
        send(&w.options);
        let first = w.idle(0);
        let rails = first.rails();
        let points = [
            on_screen(150.0, 420.0),
            on_screen(1700.0, 300.0),
            pos2(rails[0].0, rails[0].2),
            pos2(rails[1].1, rails[1].2),
            first.text(OPEN).center(),
            first.text("Reset").center(),
        ];
        let names = CardLook::ALL.map(|l| first.text(l.name()).center());
        let pass = |w: &mut Window, i: usize| {
            let ms = i as u64 * 7;
            if i.is_multiple_of(25) {
                w.click(ms, names[(i / 25) % 3]).textures
            } else {
                w.run(ms, vec![moved(points[i % points.len()])]).textures
            }
        };
        for i in 0..100 {
            pass(&mut w, i);
        }
        let memory = w.ctx.memory(|m| m.data.len());
        let galleys = w.ctx.fonts(|f| f.num_galleys_in_cache());
        let textures: usize = (100..1100).map(|i| pass(&mut w, i)).sum();
        assert_eq!(textures, 0);
        assert_eq!(w.ctx.memory(|m| m.data.len()), memory);
        assert!(w.ctx.fonts(|f| f.num_galleys_in_cache()) <= galleys * 2 + 10);
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "a timing, for a release build: cargo test -p augur-ui --release options::tests::a_drag_pass"
    )]
    fn a_drag_pass_takes_under_4_ms_in_a_release_build() {
        // The busiest pass: a moved tracker at 145 % (each pass keeps it clear) under a drag (each
        // pass moves it), and the sample in Minimal at 65 %. Painted and tessellated, as a frame is.
        let choice = Choice {
            tracker_size: 145,
            tracker_at: Some([0.02, 0.4]),
            card_size: 65,
            card_look: CardLook::Minimal,
        };
        let mut w = Window::new(choice);
        let input = |events: Vec<Event>| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 700.0))),
            events,
            ..Default::default()
        };
        let pass = |w: &mut Window, events: Vec<Event>| {
            let (options, view, now) = (&mut w.options, &w.view, w.start);
            let t = Instant::now();
            let mut out = w.ctx.run_ui(input(events), |ui| {
                options.pass(ui, view, false, now);
            });
            let painted = w.ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
            let took = t.elapsed();
            out.textures_delta.clear();
            assert!(!painted.is_empty());
            took
        };
        let taken = on_screen(100.0, 500.0);
        let along = |i: usize| taken + vec2((i % 10) as f32, (i % 5) as f32);
        // A pass to lay the widgets out: egui hits the press against them. The drag starts once the
        // pointer is more than 6 points from the press (`along(6)`), in the 20 passes before the timed.
        pass(&mut w, Vec::new());
        pass(&mut w, vec![moved(taken), button(taken, true)]);
        for i in 0..20 {
            pass(&mut w, vec![moved(along(i))]);
        }
        let mut times: Vec<Duration> = (0..50).map(|i| pass(&mut w, vec![moved(along(i))])).collect();
        times.sort();
        println!("a drag pass: {:?}", times[25]);
        assert!(times[25] < Duration::from_millis(4), "a drag pass takes {:?}", times[25]);
    }

    #[test]
    fn place_on_screen_holds_every_change_until_save() {
        let mut w = Window::new(Choice::default());
        assert!(w.idle(0).has(PLACE));
        let p = w.click_on(0, PLACE);
        assert!(p.pass.placing_changed && w.options.placing());
        let p = w.idle(0);
        assert!(p.has("Save") && p.has("Cancel") && !p.has(PLACE));
        // A move and a change that isn't the spot (a look): shown at once, sent nowhere.
        w.options.place_on_screen([0.02, 0.6]);
        assert_eq!(w.idle(100).pass.changed, None, "held while placing");
        assert_eq!(w.click_on(150, "Minimal").pass.changed, None, "every change is held");
        let p = w.click_on(200, "Save");
        let saved = p.pass.changed.expect("Save sends the draft");
        assert_eq!((saved.tracker_at, saved.card_look), (Some([0.02, 0.6]), CardLook::Minimal));
        assert!(p.pass.placing_changed && !w.options.placing());
        assert!(w.idle(300).has(PLACE));
    }

    #[test]
    fn cancel_and_esc_put_everything_back_and_send_nothing() {
        for esc in [false, true] {
            let start = Choice { tracker_size: 120, ..Choice::default() };
            let mut w = Window::new(start);
            w.click_on(0, PLACE);
            w.options.place_on_screen([0.02, 0.6]);
            w.click_on(100, "Minimal");
            let p = if esc { w.run(200, vec![key(Key::Escape)]) } else { w.click_on(200, "Cancel") };
            assert_eq!(p.pass.changed, None, "esc {esc}");
            assert_eq!(w.options.choice(), start, "esc {esc}");
            assert!(!w.options.placing());
            if esc {
                assert!(!w.ctx.input(|i| i.key_pressed(Key::Escape)), "Esc taken: the window stays open");
            }
        }
    }

    #[test]
    fn esc_answers_a_logs_question_before_it_ends_placing() {
        let mut w = Window::new(Choice::default());
        w.click_on(0, PLACE);
        w.click_on(100, CLEAR);
        assert!(w.idle(100).has(ASK));
        w.run(200, vec![key(Key::Escape)]);
        let p = w.idle(200);
        assert!(!p.has(ASK) && w.options.placing(), "the first Esc is the question's No");
        w.run(300, vec![key(Key::Escape)]);
        assert!(!w.options.placing());
    }

    #[test]
    fn placing_is_offered_only_before_a_game_and_a_game_start_ends_it() {
        for s in [Status::WaitingForLeague, Status::LeagueOpen, Status::InLobby] {
            assert!(before_game(s), "{s:?}");
        }
        for s in [Status::InGame, Status::ReadingCards, Status::SetBorderless] {
            assert!(!before_game(s), "{s:?}");
        }
        let mut w = Window::new(Choice::default());
        w.view.status = Status::InGame;
        assert!(w.idle(0).has(PLACE), "drawn, greyed: one height");
        w.click_on(0, PLACE);
        assert!(!w.options.placing(), "greyed: takes no click");
        let mut w = Window::new(Choice::default());
        w.click_on(0, PLACE);
        w.options.place_on_screen([0.02, 0.6]);
        w.view.status = Status::InGame;
        let p = w.idle(100);
        assert!(!w.options.placing() && p.pass.placing_changed && p.pass.changed.is_none());
        assert_eq!(w.options.choice(), Choice::default());
        // The view change that starts a game reaches the window.
        let before = View { status: Status::InLobby, ..view() };
        assert!(redraws(&before, &View { status: Status::InGame, ..before.clone() }));
        assert!(!redraws(&before, &View { status: Status::LeagueOpen, ..before.clone() }));
    }

    #[test]
    fn a_game_start_with_no_pass_ends_placing_and_its_end_brings_no_box_back() {
        // Minimized, the window gets no pass: the main window's tick tells it of the game.
        let start = Choice { tracker_size: 120, ..Choice::default() };
        let mut w = Window::new(start);
        w.click_on(0, PLACE);
        w.options.place_on_screen([0.02, 0.6]);
        w.options.leave_placing_for(Status::LeagueOpen);
        assert!(w.options.placing(), "before a game it stays");
        w.options.leave_placing_for(Status::InGame);
        assert!(!w.options.placing(), "a game's start ends placing");
        assert_eq!(w.options.choice(), start, "and keeps nothing");
        assert!(!box_shows(w.options.placing(), Status::InLobby), "no box after the game");
        // Restored after the game: Place on screen, nothing to save.
        w.view.status = Status::InLobby;
        let p = w.idle(100);
        assert!(p.has(PLACE) && !w.options.placing());
        assert_eq!(p.pass.changed, None);
        assert!(!p.pass.placing_changed);
    }

    #[test]
    fn the_row_s_change_leaves_the_focus_on_the_controls_after_it() {
        // Placing, the focus on Open logs, whose id is egui's next after the rows above it (from the
        // screen: Cancel, Save, the tracker's knob and Reset, the looks, the card notes' knob and
        // Reset, Reset all, Clear logs, Open logs). A game's start ends placing and the row shows one
        // button for two: Open logs keeps the focus.
        let mut w = Window::new(Choice::default());
        w.click_on(0, PLACE);
        for _ in 0..10 {
            w.key(100, Key::Tab);
        }
        assert!(ring_on(&w.idle(100), OPEN), "on Open logs");
        w.view.status = Status::InGame;
        w.idle(200);
        let p = w.idle(300);
        assert!(!w.options.placing());
        assert!(ring_on(&p, OPEN), "still on Open logs: {:?}", p.ring());
    }

    #[test]
    fn the_box_shows_only_while_placing_before_a_game() {
        assert!(box_shows(true, Status::LeagueOpen) && box_shows(true, Status::InLobby));
        assert!(!box_shows(true, Status::InGame) && !box_shows(true, Status::ReadingCards));
        assert!(!box_shows(false, Status::LeagueOpen));
    }

    #[test]
    fn placing_takes_the_focus_to_the_screen_and_gives_it_back_to_the_button() {
        let mut w = Window::new(Choice::default());
        let screen = Rect::from_min_size(pos2(PAD_X, PAD_Y), SCREEN).expand(theme::FOCUS_GAP);
        // Tab: the screen, then Place on screen.
        w.key(0, Key::Tab);
        w.key(0, Key::Tab);
        let p = w.idle(0);
        assert!(p.ring().is_some_and(|r| r.contains(p.text(PLACE).center())), "Tab reaches it");
        w.key(0, Key::Enter);
        assert_eq!(w.idle(0).ring(), Some(screen), "the arrows move the box at once");
        let before = w.options.choice();
        w.key(100, Key::ArrowDown);
        assert_ne!(w.options.choice(), before, "the arrows nudge the draft");
        w.key(200, Key::Tab);
        w.key(200, Key::Tab);
        let p = w.idle(200);
        assert!(p.ring().is_some_and(|r| r.contains(p.text("Save").center())), "Tab: Cancel, then Save");
        w.key(300, Key::Enter);
        let p = w.idle(300);
        assert!(p.ring().is_some_and(|r| r.contains(p.text(PLACE).center())), "back on Place on screen");
    }
}

/// The Options window's title. Not "Augur": the one-Augur guard raises the window it finds by that
/// title, and that has to be the main one.
pub const OPTIONS_TITLE: &str = "Augur options";

/// The Options window's viewport id.
pub fn options_id() -> ViewportId {
    ViewportId::from_hash_of("augur-options")
}

/// The size the window is made at: the main window's width, and its content's height (638.4
/// points, asked as 639), so its first pass asks no resize.
pub const FIRST_SIZE: egui::Vec2 = egui::vec2(crate::theme::MAIN_WIDTH, 639.0);

/// An opening with no pass of the window this long after the gear: it can't be drawn.
pub const WATCHDOG: Duration = Duration::from_secs(5);

/// augur.log's line for that, once a run.
pub const UNDRAWN: &str = "The Options window couldn't be drawn";

/// Whether no game is on. The in-game overlay is click-through, so placing the tracker on screen is
/// offered only outside a game.
pub fn before_game(status: Status) -> bool {
    matches!(status, Status::WaitingForLeague | Status::LeagueOpen | Status::InLobby)
}

/// The box window shows: while Options places the tracker, before a game. The app's windows ask
/// this, not only the Options window, whose pass may not run (minimized) when a game starts.
pub fn box_shows(placing: bool, status: Status) -> bool {
    placing && before_game(status)
}

/// Whether the Options window redraws for the game loop's `new` view after `shown`: for what its
/// logs row shows, the clear count ("Logs cleared") and whether the logs are on; and whether a game
/// is on (Place on screen greys, and a game's start ends placing).
pub fn redraws(shown: &View, new: &View) -> bool {
    shown.cleared != new.cleared
        || shown.logs_on != new.logs_on
        || before_game(shown.status) != before_game(new.status)
}

/// `at`, the top-left of a window `size` big, moved into `work` as far as it fits; the top and left
/// edges win when it's bigger.
fn keep_in(at: egui::Pos2, size: egui::Vec2, work: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        at.x.min(work.right() - size.x).max(work.left()),
        at.y.min(work.bottom() - size.y).max(work.top()),
    )
}

/// The Options window's life across passes, on the UI thread. Whether it's open is
/// `Shared.options_open`, which both the main window's pass and the window's own reach; the rest is
/// here:
/// - the gear opens it on the main window, or brings it to the front;
/// - each opening has one `ViewportBuilder`, the same value every pass, so egui never sends the
///   window a change;
/// - its first pass gives it the dark title bar; its size is asked once (`resize`), and once it has
///   settled it moves once, onto the main window's centre, kept in its monitor's work area;
/// - its × or Esc closes it, and asks the main window for the pass that leaves it out;
/// - an opening with no pass in `WATCHDOG` is given up, each time, and said once a run.
#[derive(Debug, Default)]
pub struct Life {
    /// The app's icon, the main window's own.
    icon: Option<Arc<IconData>>,
    /// This opening's builder.
    builder: Option<ViewportBuilder>,
    /// The main window's centre at the gear's click, where the window goes once its size settles.
    centre: Option<egui::Pos2>,
    centred: bool,
    /// The size this opening last asked, and the window's inner size then.
    size_asked: Option<(egui::Vec2, Option<egui::Vec2>)>,
    /// When this opening began; whether the window has had a pass since; said this run that one
    /// never came.
    opened: Option<Instant>,
    drawn: bool,
    said: bool,
}

impl Life {
    /// The window's life, each opening's builder carrying the app's `icon`.
    pub fn new(icon: Option<Arc<IconData>>) -> Life {
        Life { icon, ..Life::default() }
    }

    /// The gear, in the main window's pass at `now`, with the window `open` or not. A closed one
    /// opens: `open` is set, this opening's builder is made, placed on the main window's centre as
    /// this pass's input has it, and the main window is asked for a pass `WATCHDOG` on, to check the
    /// window came. An open one is restored if minimized and brought to the front. Whether it
    /// opened.
    pub fn gear(&mut self, ctx: &Context, open: &mut bool, now: Instant) -> bool {
        if *open {
            ctx.send_viewport_cmd_to(options_id(), ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(options_id(), ViewportCommand::Focus);
            return false;
        }
        *open = true;
        self.centre = ctx.input(|i| i.viewport().outer_rect).map(|r| r.center());
        let mut builder = ViewportBuilder::default()
            .with_title(OPTIONS_TITLE)
            .with_inner_size(FIRST_SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_drag_and_drop(false);
        if let Some(centre) = self.centre {
            builder = builder.with_position(centre - FIRST_SIZE / 2.0);
        }
        if let Some(icon) = &self.icon {
            builder = builder.with_icon(icon.clone());
        }
        self.builder = Some(builder);
        (self.centred, self.size_asked, self.opened, self.drawn) = (false, None, Some(now), false);
        ctx.request_repaint_after_for(WATCHDOG, ViewportId::ROOT);
        true
    }

    /// This opening's builder: the same value every pass of it.
    pub fn builder(&self) -> ViewportBuilder {
        self.builder.clone().unwrap_or_default()
    }

    /// Opened, and no pass of the window yet: the main window asks for its first.
    pub fn awaited(&self) -> bool {
        self.opened.is_some() && !self.drawn
    }

    /// At the start of each of the window's own passes: it's drawn. The first of an opening also
    /// gives it the main window's dark title bar.
    pub fn began(&mut self, ctx: &Context) {
        if !self.drawn {
            self.drawn = true;
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
        }
    }

    /// In the window's own pass, the content's commands, sent. An `InnerSize` (asked until the
    /// window's height fits its content) goes once an opening, and again only once the window's
    /// inner size has changed since: each ask brings another pass, so a size Windows refuses would
    /// otherwise be asked every pass. Whether a size is being asked: an ask the window hasn't
    /// answered by its next pass (the same inner size) is its answer, and the size has settled.
    pub fn resize(&mut self, ctx: &Context, commands: &[ViewportCommand]) -> bool {
        let inner = ctx.input(|i| i.viewport().inner_rect).map(|r| r.size());
        let mut asking = false;
        for c in commands {
            if let ViewportCommand::InnerSize(want) = *c {
                if self.size_asked == Some((want, inner)) {
                    continue;
                }
                (self.size_asked, asking) = (Some((want, inner)), true);
            }
            ctx.send_viewport_cmd(c.clone());
        }
        asking
    }

    /// After a pass of the window that asked for its size (`asked`, as `resize` said) or didn't:
    /// the first pass of an opening whose size has settled moves the window once, onto the main
    /// window's centre at the gear's click, kept inside `work` (its monitor's work area, in
    /// physical pixels; `None` when Windows doesn't say), the top edge first, so its title bar is
    /// on the screen. `work` is asked only then.
    pub fn settle(&mut self, ctx: &Context, asked: bool, work: impl FnOnce() -> Option<geometry::Rect>) {
        if asked || self.centred {
            return;
        }
        let Some(outer) = ctx.input(|i| i.viewport().outer_rect) else { return };
        self.centred = true;
        let Some(centre) = self.centre else { return };
        let mut at = centre - outer.size() / 2.0;
        if let Some(w) = work() {
            let ppp = ctx.pixels_per_point();
            let area = egui::Rect::from_min_size(
                egui::pos2(w.x as f32, w.y as f32) / ppp,
                egui::vec2(w.w as f32, w.h as f32) / ppp,
            );
            at = keep_in(at, outer.size(), area);
        }
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(at));
    }

    /// In the window's own pass, after its content's: its × or Esc closes it. `open` is cleared and
    /// the main window asked for a pass, which leaves the window out, so egui closes it; while the
    /// main window is minimized its `logic` asks for that pass, as the flag changed. An Esc the
    /// content took (its No while "Delete all logs?" asks) doesn't count. Whether it closed.
    pub fn closing(&mut self, ctx: &Context, open: &mut bool) -> bool {
        if !ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
            return false;
        }
        *open = false;
        self.opened = None;
        ctx.request_repaint_of(ViewportId::ROOT);
        true
    }

    /// In the main window's `logic` at `now`, with the window `open` or not: while an opening has
    /// had no pass, the main window looks again when the wait ends. Past `WATCHDOG` the opening is
    /// given up: `Some`, for the main window to leave the window out, so the gear can try again,
    /// holding `UNDRAWN` for augur.log the first time a run and `None` after.
    pub fn watch(&mut self, ctx: &Context, open: bool, now: Instant) -> Option<Option<&'static str>> {
        let opened = self.opened.filter(|_| open && !self.drawn)?;
        let waited = now.saturating_duration_since(opened);
        if waited < WATCHDOG {
            ctx.request_repaint_after_for(WATCHDOG - waited, ViewportId::ROOT);
            return None;
        }
        self.opened = None;
        let first = !std::mem::replace(&mut self.said, true);
        Some(first.then_some(UNDRAWN))
    }
}

#[cfg(test)]
mod life_tests {
    use super::*;
    use augur_core::game::Status;
    use egui::{Event, Modifiers, RawInput, ViewportEvent, pos2, vec2};

    /// The main window's outer rect in these tests: 400 x 300 points at (800, 400).
    const MAIN: egui::Rect = egui::Rect { min: pos2(800.0, 400.0), max: pos2(1200.0, 700.0) };

    /// The input of a pass of a window whose outer rect is `outer`, at one pixel a point.
    fn input(outer: Option<egui::Rect>) -> RawInput {
        let mut input = RawInput::default();
        let vp = input.viewports.entry(ViewportId::ROOT).or_default();
        (vp.outer_rect, vp.inner_rect, vp.native_pixels_per_point) = (outer, outer, Some(1.0));
        input
    }

    /// One pass of `input`, running `f` on its context; its output.
    fn pass(ctx: &Context, input: RawInput, mut f: impl FnMut(&Context)) -> egui::FullOutput {
        let mut out = ctx.run_ui(input, |ui| f(ui.ctx()));
        out.textures_delta.clear();
        out
    }

    /// The commands a pass sent the viewport `id`, egui's own theme sync left out.
    fn sent(out: &egui::FullOutput, id: ViewportId) -> Vec<ViewportCommand> {
        let all = out.viewport_output.get(&id).map(|v| v.commands.clone()).unwrap_or_default();
        all.into_iter().filter(|c| *c != ViewportCommand::SetTheme(SystemTheme::SystemDefault)).collect()
    }

    /// How long until the main window's next pass, as a pass left it.
    fn main_due(out: &egui::FullOutput) -> Duration {
        out.viewport_output[&ViewportId::ROOT].repaint_delay
    }

    /// A context past its first passes, which ask for passes of their own.
    fn ctx() -> Context {
        let ctx = Context::default();
        for _ in 0..2 {
            pass(&ctx, input(Some(MAIN)), |_| {});
        }
        ctx
    }

    fn icon() -> Arc<IconData> {
        Arc::new(IconData { rgba: vec![255; 4], width: 1, height: 1 })
    }

    #[test]
    fn the_gear_opens_it_on_the_main_window_with_the_app_s_icon_and_checks_it_came() {
        let (ctx, icon, t) = (ctx(), icon(), Instant::now());
        let mut life = Life::new(Some(icon.clone()));
        let (mut open, mut opened) = (false, false);
        let out = pass(&ctx, input(Some(MAIN)), |ctx| opened = life.gear(ctx, &mut open, t));
        assert!(opened && open);
        let b = life.builder();
        assert_eq!(b.title.as_deref(), Some("Augur options"));
        assert_ne!(b.title.as_deref(), Some("Augur"), "the one-Augur guard raises the window titled Augur");
        assert_eq!(
            (b.inner_size, b.resizable, b.maximize_button),
            (Some(FIRST_SIZE), Some(false), Some(false))
        );
        assert_eq!(b.position, Some(MAIN.center() - FIRST_SIZE / 2.0), "on the main window's centre");
        assert!(b.icon.as_ref().is_some_and(|i| Arc::ptr_eq(i, &icon)), "the main window's own icon");
        assert_eq!(main_due(&out), WATCHDOG, "the main window looks again in 5 s");
        assert!(life.awaited());
        assert_eq!(options_id(), ViewportId::from_hash_of("augur-options"));
        assert_ne!(options_id(), ViewportId::ROOT);
    }

    #[test]
    fn the_gear_makes_one_window_however_often_it_s_clicked_and_brings_it_to_the_front() {
        let (ctx, t) = (ctx(), Instant::now());
        // As eframe: each viewport a window of its own.
        ctx.set_embed_viewports(false);
        let mut life = Life::new(None);
        let mut open = false;
        let mut builders = Vec::new();
        for click in 0..5 {
            let out = pass(&ctx, input(Some(MAIN)), |ctx| {
                life.gear(ctx, &mut open, t);
                // As the main window's pass keeps it while it's open.
                ctx.show_viewport_deferred(options_id(), life.builder(), |_, _| {});
            });
            let others: Vec<&ViewportId> =
                out.viewport_output.keys().filter(|id| **id != ViewportId::ROOT).collect();
            assert_eq!(others, [&options_id()], "click {click}: one window");
            builders.push(out.viewport_output[&options_id()].builder.clone());
            let front = if click == 0 {
                vec![]
            } else {
                vec![ViewportCommand::Minimized(false), ViewportCommand::Focus]
            };
            assert_eq!(sent(&out, options_id()), front, "click {click}");
        }
        assert!(
            builders.windows(2).all(|w| w[0] == w[1]),
            "the same builder every pass: egui sends it nothing"
        );
    }

    #[test]
    fn its_first_pass_gives_it_the_dark_title_bar_once_and_egui_leaves_it_dark() {
        let dark = ViewportCommand::SetTheme(SystemTheme::Dark);
        // A window's very first pass, with egui's own theme sync on or off: the theme commands it
        // sent, and how many the next pass sent.
        let first = |sync_off: bool| {
            let ctx = Context::default();
            if sync_off {
                crate::shell::dark_title_bars(&ctx);
            }
            let mut life = Life::new(None);
            let mut open = false;
            let themes = |out: &egui::FullOutput| -> Vec<ViewportCommand> {
                let cmds = &out.viewport_output[&ViewportId::ROOT].commands;
                cmds.iter().filter(|c| matches!(c, ViewportCommand::SetTheme(_))).cloned().collect()
            };
            let out = pass(&ctx, input(Some(MAIN)), |ctx| {
                life.gear(ctx, &mut open, Instant::now());
                life.began(ctx);
            });
            let again = pass(&ctx, input(Some(MAIN)), |ctx| life.began(ctx));
            (themes(&out), themes(&again).len())
        };
        assert_eq!(
            first(false).0,
            [dark.clone(), ViewportCommand::SetTheme(SystemTheme::SystemDefault)],
            "egui's own sync would follow ours with the system's"
        );
        assert_eq!(first(true), (vec![dark], 0), "with it off ours holds, sent once an opening");
    }

    #[test]
    fn once_its_size_has_settled_it_moves_once_onto_the_main_window_s_centre() {
        let (ctx, t) = (ctx(), Instant::now());
        let mut life = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t);
        });
        // The window as made: somewhere else, its height not yet its content's.
        let outer = egui::Rect::from_min_size(pos2(100.0, 100.0), vec2(402.0, 656.0));
        let out = pass(&ctx, input(Some(outer)), |ctx| life.settle(ctx, true, || None));
        assert!(sent(&out, ViewportId::ROOT).is_empty(), "still sizing");
        let out = pass(&ctx, input(Some(outer)), |ctx| life.settle(ctx, false, || None));
        assert_eq!(
            sent(&out, ViewportId::ROOT),
            [ViewportCommand::OuterPosition(MAIN.center() - outer.size() / 2.0)]
        );
        let out = pass(&ctx, input(Some(outer)), |ctx| life.settle(ctx, false, || None));
        assert!(sent(&out, ViewportId::ROOT).is_empty(), "once an opening");
        // The next opening is placed again.
        open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t);
        });
        let out = pass(&ctx, input(Some(outer)), |ctx| life.settle(ctx, false, || None));
        assert_eq!(sent(&out, ViewportId::ROOT).len(), 1);
    }

    #[test]
    fn at_150_percent_on_a_1080p_screen_it_fits_the_work_area_and_is_kept_inside_it_top_first() {
        // 1920 x 1080 at 150 %, less a 72 px taskbar: 1280 x 672 points of work area.
        let work = geometry::Rect { x: 0, y: 0, w: 1920, h: 1008 };
        // Windows' title bar at 150 % is about 46 px: 31 points.
        let (ppp, bar) = (1.5, 31.0);
        let outer_size = vec2(FIRST_SIZE.x + 2.0, FIRST_SIZE.y + bar);
        // 639 + 31 = 670 points, in 672.
        assert!(outer_size.y <= work.h as f32 / ppp, "{outer_size:?} in {} points", work.h as f32 / ppp);
        let scaled = |outer: egui::Rect| {
            let mut i = input(Some(outer));
            i.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
            i
        };
        // Where the window goes, opened on `main` and settled at `size`.
        let placed = |main: egui::Rect, size: egui::Vec2| {
            let ctx = ctx();
            let mut life = Life::new(None);
            let mut open = false;
            pass(&ctx, scaled(main), |ctx| {
                life.gear(ctx, &mut open, Instant::now());
            });
            let out = pass(&ctx, scaled(egui::Rect::from_min_size(pos2(0.0, 0.0), size)), |ctx| {
                life.settle(ctx, false, || Some(work))
            });
            match sent(&out, ViewportId::ROOT).as_slice() {
                [ViewportCommand::OuterPosition(p)] => *p,
                other => panic!("{other:?}"),
            }
        };
        // The main window low on the screen: centred on it, the window would run under the taskbar.
        let low = egui::Rect::from_center_size(pos2(640.0, 560.0), vec2(400.0, 250.0));
        let p = placed(low, outer_size);
        assert_eq!(p.y, 672.0 - outer_size.y, "its bottom on the work area's: {p:?}");
        assert_eq!(p.y, 2.0);
        assert_eq!(p.x, 640.0 - outer_size.x / 2.0, "across, still on the main window's centre");
        // Taller than the work area: its top edge, with the title bar, stays on the screen.
        assert_eq!(placed(low, vec2(402.0, 800.0)).y, 0.0);
        // Past the screen's left edge: kept in.
        assert_eq!(
            placed(egui::Rect::from_center_size(pos2(50.0, 300.0), vec2(400.0, 250.0)), outer_size).x,
            0.0
        );
    }

    /// A context with Augur's fonts (egui's faces in place of Segoe UI), past its first passes.
    fn fonts_ctx() -> Context {
        let ctx = Context::default();
        crate::fonts::install(&ctx, crate::fonts::UiFaces::default());
        for _ in 0..2 {
            pass(&ctx, input(Some(MAIN)), |_| {});
        }
        ctx
    }

    /// One pass of the Options window as the app runs it (its content, then `resize` and `settle`)
    /// at `now`, Windows holding it at `inner` in the work area `work`: what it sent, and when it
    /// asked to pass again.
    fn window_pass(
        ctx: &Context,
        life: &mut Life,
        options: &mut Options,
        inner: egui::Rect,
        work: Option<geometry::Rect>,
        now: Instant,
    ) -> (Vec<ViewportCommand>, Duration) {
        let view = view();
        let mut input = input(Some(inner));
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(FIRST_SIZE.x, 700.0)));
        let mut out = ctx.run_ui(input, |ui| {
            let pass = options.pass(ui, &view, false, now);
            let asked = life.resize(ui.ctx(), &pass.commands);
            life.settle(ui.ctx(), asked, || work);
        });
        out.textures_delta.clear();
        (sent(&out, ViewportId::ROOT), main_due(&out))
    }

    #[test]
    fn a_size_windows_refuses_is_asked_once_an_opening_and_then_the_window_is_placed() {
        let (ctx, t) = (fonts_ctx(), Instant::now());
        let mut life = Life::new(None);
        let mut open = false;
        let opening = |life: &mut Life, open: &mut bool| {
            *open = false;
            pass(&ctx, input(Some(MAIN)), |ctx| {
                life.gear(ctx, open, t);
            });
            Options::new(Choice::default(), &view())
        };
        // Windows holds the window 40 points short of its content (as at 175 % on a 1080p screen),
        // and taller than its work area: 500 pixels from 50 down.
        let short = egui::Rect::from_min_size(pos2(100.0, 100.0), FIRST_SIZE - vec2(0.0, 40.0));
        let work = geometry::Rect { x: 0, y: 50, w: 1920, h: 500 };
        let ask = ViewportCommand::InnerSize(FIRST_SIZE);
        let placed = ViewportCommand::OuterPosition(pos2(MAIN.center().x - short.width() / 2.0, 50.0));
        let mut options = opening(&mut life, &mut open);
        let passes: Vec<_> =
            (0..5).map(|_| window_pass(&ctx, &mut life, &mut options, short, Some(work), t)).collect();
        assert_eq!(passes[0].0, vec![ask.clone()], "asked once");
        assert_eq!(passes[1].0, vec![placed], "unanswered, so settled: placed, top edge first");
        // Nothing more. Each command asks for a pass (egui gives each request two), and then none.
        assert!(passes[2..].iter().all(|(sent, _)| sent.is_empty()), "{passes:?}");
        assert!(passes[3..].iter().all(|(_, due)| *due == Duration::MAX), "no pass of its own: {passes:?}");
        // Its inner size changes (a move to a monitor of another scale): asked once more.
        let shorter = egui::Rect::from_min_size(short.min, short.size() - vec2(0.0, 20.0));
        let again: Vec<_> =
            (0..3).map(|_| window_pass(&ctx, &mut life, &mut options, shorter, None, t).0).collect();
        assert_eq!(again, [vec![ask.clone()], vec![], vec![]]);
        // The next opening asks again, even at the inner size the last ask was refused at, and is
        // placed again.
        let mut options = opening(&mut life, &mut open);
        let next: Vec<_> =
            (0..3).map(|_| window_pass(&ctx, &mut life, &mut options, shorter, None, t).0).collect();
        let placed = ViewportCommand::OuterPosition(MAIN.center() - shorter.size() / 2.0);
        assert_eq!(next, [vec![ask], vec![placed], vec![]]);
    }

    #[test]
    fn a_window_that_takes_the_asked_size_is_placed_and_asked_nothing_more() {
        let (ctx, t) = (fonts_ctx(), Instant::now());
        let mut life = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t);
        });
        let mut options = Options::new(Choice::default(), &view());
        let short = egui::Rect::from_min_size(pos2(100.0, 100.0), FIRST_SIZE - vec2(0.0, 40.0));
        let asked = window_pass(&ctx, &mut life, &mut options, short, None, t).0;
        assert_eq!(asked, [ViewportCommand::InnerSize(FIRST_SIZE)]);
        // It took the size.
        let fitted = egui::Rect::from_min_size(short.min, FIRST_SIZE);
        let passes: Vec<_> =
            (0..4).map(|_| window_pass(&ctx, &mut life, &mut options, fitted, None, t)).collect();
        assert_eq!(passes[0].0, [ViewportCommand::OuterPosition(MAIN.center() - FIRST_SIZE / 2.0)]);
        assert!(passes[1..].iter().all(|(sent, _)| sent.is_empty()), "{passes:?}");
        assert!(passes[2..].iter().all(|(_, due)| *due == Duration::MAX), "no pass of its own: {passes:?}");
    }

    #[test]
    fn its_close_button_or_esc_closes_it_and_asks_the_main_window_for_the_pass_that_leaves_it_out() {
        let t = Instant::now();
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for how in ["the close button", "Esc"] {
            let ctx = ctx();
            let mut life = Life::new(None);
            let mut open = false;
            pass(&ctx, input(Some(MAIN)), |ctx| {
                life.gear(ctx, &mut open, t);
            });
            pass(&ctx, input(Some(MAIN)), |ctx| assert!(!life.closing(ctx, &mut open), "{how}: not yet"));
            assert!(open);
            let mut closing = input(Some(MAIN));
            if how == "Esc" {
                closing.events.push(esc.clone());
            } else {
                closing.viewports.get_mut(&ViewportId::ROOT).unwrap().events.push(ViewportEvent::Close);
            }
            let mut closed = false;
            let out = pass(&ctx, closing, |ctx| closed = life.closing(ctx, &mut open));
            assert!(closed && !open, "{how}");
            assert_eq!(main_due(&out), Duration::ZERO, "{how}: the main window passes at once");
            assert!(!life.awaited());
        }
        // While "Delete all logs?" asks, Esc is its No: the content takes the key first.
        let ctx = ctx();
        let mut life = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t);
        });
        let mut asking = input(Some(MAIN));
        asking.events.push(esc);
        let mut closed = true;
        pass(&ctx, asking, |ctx| {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            closed = life.closing(ctx, &mut open);
        });
        assert!(!closed && open);
    }

    #[test]
    fn an_opening_with_no_pass_in_five_seconds_is_given_up_each_time_and_said_once_a_run() {
        let (ctx, t) = (ctx(), Instant::now());
        let s = Duration::from_secs;
        // As the main window's `logic` at `now`: whether the opening is given up and with what line,
        // and when the main window looks again.
        let logic = |life: &mut Life, open: bool, now: Instant| {
            let mut gave_up = None;
            let out = pass(&ctx, input(Some(MAIN)), |ctx| gave_up = life.watch(ctx, open, now));
            (gave_up, main_due(&out))
        };
        let mut life = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t);
        });
        assert_eq!(logic(&mut life, true, t + s(1)), (None, s(4)), "it looks again when the wait ends");
        assert_eq!(logic(&mut life, true, t + s(5)), (Some(Some(UNDRAWN)), Duration::MAX), "said");
        assert_eq!(logic(&mut life, true, t + s(9)), (None, Duration::MAX), "given up once an opening");
        // A later opening that doesn't come either: given up too, so the gear can try again, and
        // not said again.
        open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            life.gear(ctx, &mut open, t + s(20));
        });
        assert_eq!(logic(&mut life, true, t + s(21)), (None, s(4)), "watched");
        assert_eq!(logic(&mut life, true, t + s(25)), (Some(None), Duration::MAX), "given up, unsaid");
        assert_eq!(logic(&mut life, true, t + s(30)), (None, Duration::MAX));
        // A window that drew, or one that closed, isn't watched.
        let mut drawn = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            drawn.gear(ctx, &mut open, t);
            drawn.began(ctx);
        });
        // `began`'s SetTheme(Dark) asks the main window for one more pass (`send_viewport_cmd`
        // repaints its target): let it run, so the next one shows what `watch` asks.
        pass(&ctx, input(Some(MAIN)), |_| {});
        assert_eq!(logic(&mut drawn, true, t + s(10)), (None, Duration::MAX));
        let mut gone = Life::new(None);
        let mut open = false;
        pass(&ctx, input(Some(MAIN)), |ctx| {
            gone.gear(ctx, &mut open, t);
        });
        assert_eq!(logic(&mut gone, false, t + s(10)), (None, Duration::MAX));
        assert_eq!((UNDRAWN, WATCHDOG), ("The Options window couldn't be drawn", s(5)));
    }

    /// The main window's view, as the game loop publishes it before a game.
    fn view() -> View {
        View {
            status: Status::WaitingForLeague,
            champion: None,
            data: "Patch 16.24".into(),
            logs_on: true,
            cleared: 0,
            reading_off: false,
            old_launcher: false,
        }
    }

    #[test]
    fn it_is_made_at_its_content_s_size_so_its_first_pass_asks_no_resize() {
        // egui's faces in place of Segoe UI, as the content's own tests: every row's height is
        // fixed, so the faces don't change it.
        let ctx = Context::default();
        crate::fonts::install(&ctx, crate::fonts::UiFaces::default());
        let view = view();
        let mut options = Options::new(Choice::default(), &view);
        let mut input = input(Some(egui::Rect::from_min_size(pos2(760.0, 200.0), FIRST_SIZE)));
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(FIRST_SIZE.x, 700.0)));
        let mut asked = None;
        ctx.run_ui(input, |ui| asked = Some(options.pass(ui, &view, false, Instant::now()).commands))
            .textures_delta
            .clear();
        assert_eq!(asked, Some(vec![]), "a window made at FIRST_SIZE already fits its content");
        assert_eq!(FIRST_SIZE.x, crate::theme::MAIN_WIDTH);
    }

    #[test]
    fn the_window_redraws_for_what_its_logs_row_shows_and_a_game_s_start_and_nothing_else() {
        let view = view();
        assert!(!redraws(&view, &view.clone()));
        assert!(redraws(&view, &View { cleared: 1, ..view.clone() }), "Logs cleared");
        assert!(redraws(&view, &View { logs_on: false, ..view.clone() }), "Clear logs goes");
        assert!(redraws(&view, &View { status: Status::InGame, ..view.clone() }), "a game starts");
        let busy = View {
            status: Status::InLobby,
            champion: Some("Annie".into()),
            data: "Patch 16.25".into(),
            ..view.clone()
        };
        assert!(!redraws(&view, &busy));
    }
}
