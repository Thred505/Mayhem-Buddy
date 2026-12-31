//! The main window: the brush wordmark with the gear that opens the Options window, what Augur is
//! doing (brush-lettered, with your champion in red ink), how to turn card reading on when it's
//! off, where the new augur.exe is when the one that started Augur is older, the data it uses, and
//! Quit. Status only: picks and cards belong to the overlay, the spells to their own window beside
//! the League client, and the options and the logs to the Options window.

use crate::theme::{self, DATA, INK, MAIN_WIDTH, SUB, TEXT};
use crate::{brand, fonts};
use augur_core::game::Status;
use egui::epaint::TextShape;
use egui::{
    Align, Color32, Galley, Layout, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2,
};
use std::f32::consts::TAU;
use std::sync::Arc;

/// The sub-line's width: it wraps 14 points short of the 344-point text column, so a long line
/// ends clear of the window's right edge.
const SUB_WIDTH: f32 = 330.0;
/// The least space between the data line and the buttons, on top of the row's 6-point spacing
/// between items.
const DATA_GAP: f32 = 12.0;
/// The gear: its ink's size, its middle from the wordmark box's top-right corner, and its hit
/// square. Its ink runs 342–360, so it ends where Quit's text does, a button's padding in from the
/// column's right edge, level with the wordmark's letters.
const GEAR: f32 = 18.0;
const GEAR_AT: Vec2 = vec2(-21.0, 26.0);
const GEAR_HIT: f32 = 30.0;
/// The data line's row height: two rows fit the buttons' 30-point row in any 12-point face.
const DATA_ROW: f32 = 14.0;
/// Under the status lines while Windows has no English OCR (`View::reading_off`): how to turn card
/// reading on.
pub const READING_OFF: &str = "Card reading needs Windows' English language pack: Settings → Time & language → \
    Language → add English (United States), then restart Augur.";
/// Under the status lines when the augur.exe that started Augur is older than the newest launcher
/// worth having (`View::old_launcher`).
pub const OLD_LAUNCHER: &str = "A newer augur.exe is on the Releases page. Download it once, in place of yours, then quit \
    Augur and start it from the new one.";
/// The most rows the notice takes: three in egui's own sans, and one more for a wider face.
const NOTICE_ROWS: usize = 4;
/// The least space between the notice and the bottom row.
const NOTICE_GAP: f32 = 10.0;

/// Everything the main window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub status: Status,
    /// Your champion's name, once the game says.
    pub champion: Option<String>,
    /// "Patch 16.23 · 248 play styles", with " · logs off" when they are.
    pub data: String,
    /// The logs are on, so there's something to clear: the Options window's logs row has Clear logs.
    pub logs_on: bool,
    /// How many times the game loop has cleared the logs this run: the Options window's logs row
    /// says "Logs cleared" when it goes up.
    pub cleared: u32,
    /// Windows has no English OCR, so Augur doesn't read the cards this run: the window says how
    /// to turn it on.
    pub reading_off: bool,
    /// The augur.exe that started Augur is older than the newest launcher worth having: the window
    /// says where the new one is, for the whole run.
    pub old_launcher: bool,
}

/// What a click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// The gear: open the Options window, or bring it to the front.
    Options,
    Quit,
    /// The Options window's Open logs.
    OpenLogs,
    /// The Options window's Yes to "Delete all logs?": the game loop clears them.
    ClearYes,
}

/// The main window's text for one status.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub title: &'static str,
    /// Your champion, brush-lettered in ink at the start of the sub-line.
    pub name: Option<String>,
    /// The rest of the sub-line (after the name, when there is one).
    pub sub: String,
    /// The status needs the player: drawn in red ink.
    pub warn: bool,
}

/// The status line and the line under it.
pub fn lines(status: Status, champion: Option<&str>, reading_off: bool) -> Lines {
    let plain = |sub: &str| Lines { title: status.text(), name: None, sub: sub.into(), warn: false };
    let you = |doing: &str| match champion {
        Some(name) => {
            Lines { title: status.text(), name: Some(name.into()), sub: format!("· {doing}"), warn: false }
        }
        None => plain(&format!("Your champion · {doing}")),
    };
    match status {
        Status::WaitingForLeague => plain("Start the League client."),
        Status::LeagueOpen => plain("Waiting for a Mayhem game."),
        Status::InLobby => plain("Waiting for the game to start."),
        Status::InGame => you("watching for picks"),
        Status::ReadingCards => you("cards are up"),
        // With card reading off, Borderless is still needed, for the overlay.
        Status::SetBorderless if reading_off => Lines {
            warn: true,
            ..plain("Augur's overlay can't show over Fullscreen. Change it in League's Video settings.")
        },
        Status::SetBorderless => Lines {
            warn: true,
            ..plain("Augur can't see the cards in Fullscreen. Change it in League's Video settings.")
        },
    }
}

/// "Patch 16.23 · 248 play styles": the data's patch and how many play styles the loaded list
/// has, or "Patch 16.23" before a list is loaded. The list's version goes to augur.log instead.
pub fn data_line(patch: &str, styles: Option<usize>) -> String {
    match styles {
        Some(1) => format!("Patch {patch} · 1 play style"),
        Some(n) => format!("Patch {patch} · {n} play styles"),
        None => format!("Patch {patch}"),
    }
}

/// Brush lettering tilted −2° with its drop copy `drop` below (DESIGN.md: zero-blur drops).
fn brushed(ui: &Ui, galley: Arc<Galley>, pos: Pos2, color: Color32, drop: f32) {
    let angle = -2f32.to_radians();
    let shadow = Color32::from_black_alpha(115);
    let painter = ui.painter();
    painter.add(Shape::Text(
        TextShape::new(pos + vec2(0.0, drop), galley.clone(), shadow)
            .with_override_text_color(shadow)
            .with_angle(angle),
    ));
    painter.add(Shape::Text(TextShape::new(pos, galley, color).with_angle(angle)));
}

/// A notice under the status lines: a step apart from what's above, so it reads as a line of its
/// own, and `NOTICE_GAP` clear of what's below.
fn notice(ui: &mut Ui, text: &str, color: Color32, width: f32) {
    ui.add_space(4.0);
    let galley = theme::lines(ui, text, fonts::ui(13.0), color, width.min(SUB_WIDTH), NOTICE_ROWS);
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
    ui.add_space(NOTICE_GAP);
}

/// The baseline of a galley's first row, from its top.
fn baseline(galley: &Galley) -> f32 {
    galley.rows.first().and_then(|r| r.glyphs.first()).map_or(galley.size().y * 0.8, |g| g.pos.y)
}

/// The sub-line, laid out: your champion's name, then the rest of the line `rest_at` from the
/// name's corner.
struct SubLine {
    name: Option<Arc<Galley>>,
    rest: Arc<Galley>,
    rest_at: Vec2,
}

/// The sub-line in `width`: your champion brush-lettered in ink, then the rest on the same
/// baseline; without a champion, the line in up to two rows. The rest is laid out first and the
/// name gets the room it leaves, so only a name too long for the row is ever cut.
fn sub_line(ui: &Ui, text: &Lines, width: f32) -> SubLine {
    let Some(name) = &text.name else {
        let rest = theme::lines(ui, &text.sub, fonts::ui(14.0), SUB, width, 2);
        return SubLine { name: None, rest, rest_at: Vec2::ZERO };
    };
    let rest = theme::lines(ui, &text.sub, fonts::ui(14.0), SUB, width, 1);
    let name = theme::lines(ui, name, fonts::brush(22.0), INK, (width - 6.0 - rest.size().x).max(0.0), 1);
    let probe = ui.painter().layout_no_wrap("·".into(), fonts::ui(14.0), SUB);
    let rest_at = vec2(name.size().x + 6.0, baseline(&name) - baseline(&probe));
    SubLine { name: Some(name), rest, rest_at }
}

/// The width Quit takes at the row's right, with the row's spacing after it. The data line's room
/// is the rest.
fn reserve(ui: &Ui) -> f32 {
    theme::button_width(ui, "Quit") + theme::BUTTON_GAP
}

/// Paint the main window's content: the wordmark with the gear at its right, the status lines, and
/// the data line and Quit along the bottom.
pub fn draw(ui: &mut Ui, view: &View) -> Action {
    theme::note_keyboard(ui.ctx());
    let (pad_x, pad_top, pad_bottom) = (28.0, 10.0, 22.0);
    let width = MAIN_WIDTH - 2.0 * pad_x;
    let text = lines(view.status, view.champion.as_deref(), view.reading_off);
    let mut action = Action::None;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let margin =
        egui::Margin { left: pad_x as i8, right: pad_x as i8, top: pad_top as i8, bottom: pad_bottom as i8 };
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        ui.set_width(width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 62.0), Sense::hover());
        brand::wordmark(ui.painter(), rect.min, 44.0);
        if gear_button(ui, rect.right_top() + GEAR_AT).clicked() {
            action = Action::Options;
        }
        ui.add_space(12.0);
        // The status, brush-lettered like the wordmark; in red ink when it needs the player.
        let color = if text.warn { INK } else { TEXT };
        let title = theme::lines(ui, text.title, fonts::brush(34.0), color, width, 1);
        let (rect, _) = ui.allocate_exact_size(vec2(width, title.size().y), Sense::hover());
        brushed(ui, title, rect.min, color, 3.0);
        // egui's brush row is taller than its letters, so the gap under it is small.
        ui.add_space(4.0);
        let (area, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
        let sub = sub_line(ui, &text, width.min(SUB_WIDTH));
        if let Some(name) = sub.name {
            brushed(ui, name, area.min, INK, 2.0);
        }
        ui.painter().galley(area.min + sub.rest_at, sub.rest, SUB);
        // How to turn card reading on, and where the new augur.exe is: each for the whole run, so
        // the window keeps one height.
        if view.reading_off {
            notice(ui, READING_OFF, INK, width);
        }
        if view.old_launcher {
            notice(ui, OLD_LAUNCHER, SUB, width);
        }
        ui.allocate_ui_with_layout(
            vec2(width, theme::BUTTON_ROW),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing = vec2(theme::BUTTON_GAP, 0.0);
                let row_rect = ui.max_rect();
                if theme::quiet(ui, "Quit").clicked() {
                    action = Action::Quit;
                }
                // The data line left of Quit, centred on its row: it wraps to a second row rather than
                // reach it.
                let room = (row_rect.width() - reserve(ui) - DATA_GAP).max(0.0);
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &view.data,
                    0.0,
                    egui::TextFormat {
                        line_height: Some(DATA_ROW),
                        ..egui::TextFormat::simple(fonts::ui(12.0), DATA)
                    },
                );
                job.wrap = egui::text::TextWrapping {
                    max_width: room,
                    max_rows: 2,
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                let data = ui.painter().layout_job(job);
                ui.painter().galley(
                    pos2(row_rect.left(), row_rect.center().y - data.size().y / 2.0),
                    data,
                    DATA,
                );
            },
        );
    });
    action
}

/// The gear, `size` across about `c`, in `color`: a ring and eight square teeth. Painted, so it's
/// the same in any face.
fn gear(painter: &Painter, c: Pos2, size: f32, color: Color32) {
    let r = size * 0.27;
    painter.circle_stroke(c, r, Stroke::new(size * 0.17, color));
    for k in 0..8 {
        let a = k as f32 * TAU / 8.0 + TAU / 16.0;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment([c + d * r, c + d * (size * 0.5)], Stroke::new(size * 0.22, color));
    }
}

/// The gear button, its middle at `c`: a `GEAR_HIT` square takes the pointer and the keyboard's
/// focus. In `SUB` at rest, `TEXT` under the pointer, pressed or focused, as the buttons' labels.
fn gear_button(ui: &Ui, c: Pos2) -> Response {
    let hit = Rect::from_center_size(c, Vec2::splat(GEAR_HIT));
    let response = ui.interact(hit, ui.scope_id().with("gear"), Sense::click());
    let lit = response.hovered() || response.is_pointer_button_down_on() || response.has_focus();
    gear(ui.painter(), c, GEAR, if lit { TEXT } else { SUB });
    theme::focus_mark(ui, &response, theme::Around::Circle(c, GEAR / 2.0));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::pack::DataPack;

    /// `f` on a `Ui` of a headless context with Augur's fonts (egui's own in place of Segoe UI).
    fn with_ui(mut f: impl FnMut(&mut Ui)) {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        ctx.run_ui(egui::RawInput::default(), |ui| f(ui)).textures_delta.clear();
    }

    const STATUSES: [Status; 6] = [
        Status::WaitingForLeague,
        Status::LeagueOpen,
        Status::InLobby,
        Status::InGame,
        Status::ReadingCards,
        Status::SetBorderless,
    ];

    #[test]
    fn no_champion_cuts_its_sub_line() {
        // Segoe UI is wider or narrower than egui's font, so everything has to fit 40 points short.
        let spare = 40.0;
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let names = std::iter::once(None).chain(pack.champions.iter().map(|c| Some(c.name.as_str())));
        with_ui(|ui| {
            for name in names.clone() {
                for status in STATUSES {
                    for reading_off in [false, true] {
                        let sub = sub_line(ui, &lines(status, name, reading_off), SUB_WIDTH - spare);
                        let cut = sub.name.as_ref().is_some_and(|n| n.elided) || sub.rest.elided;
                        assert!(!cut, "{name:?}, {status:?}, reading off {reading_off}");
                    }
                }
            }
        });
    }

    #[test]
    fn a_name_too_long_for_its_row_never_cuts_the_rest_of_the_line() {
        let long = "Heimerdinger".repeat(3);
        with_ui(|ui| {
            for status in [Status::InGame, Status::ReadingCards] {
                let text = lines(status, Some(&long), false);
                let rest = ui.painter().layout_no_wrap(text.sub.clone(), fonts::ui(14.0), SUB).size().x;
                // From a row with a little room for the name to one wider than the sub-line's.
                for width in (0..9).map(|i| rest + 40.0 + 25.0 * i as f32) {
                    let sub = sub_line(ui, &text, width);
                    assert!(!sub.rest.elided, "{status:?} in {width}: the rest of the line is whole");
                    assert!(sub.name.is_some_and(|n| n.elided), "{status:?} in {width}: the name is cut");
                }
            }
        });
    }

    #[test]
    fn every_status_has_its_line_and_only_borderless_needs_you() {
        let lines_for = |s| lines(s, Some("Senna"), false);
        let waiting = lines_for(Status::WaitingForLeague);
        assert_eq!(
            (waiting.title, waiting.name, waiting.sub.as_str()),
            ("Waiting for League", None, "Start the League client.")
        );
        assert_eq!(lines_for(Status::LeagueOpen).sub, "Waiting for a Mayhem game.");
        assert_eq!(lines_for(Status::InLobby).sub, "Waiting for the game to start.");
        let in_game = lines_for(Status::InGame);
        assert_eq!((in_game.name.as_deref(), in_game.sub.as_str()), (Some("Senna"), "· watching for picks"));
        assert_eq!(lines_for(Status::ReadingCards).sub, "· cards are up");
        let warn = lines_for(Status::SetBorderless);
        assert_eq!((warn.title, warn.name), ("Set League to Borderless", None));
        assert!(warn.sub.starts_with("Augur can't see the cards in Fullscreen") && warn.warn);
        assert!(
            [Status::WaitingForLeague, Status::InGame, Status::ReadingCards]
                .iter()
                .all(|s| !lines_for(*s).warn)
        );
    }

    #[test]
    fn a_game_before_its_champion_is_known() {
        let l = lines(Status::InGame, None, false);
        assert_eq!((l.name, l.sub.as_str()), (None, "Your champion · watching for picks"));
    }

    #[test]
    fn the_sub_line_fits_beside_the_longest_name() {
        // Segoe UI is wider or narrower than egui's font, so everything has to fit 40 points short.
        let spare = 40.0;
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let longest = pack.champions.iter().map(|c| c.name.as_str()).max_by_key(|n| n.chars().count());
        with_ui(|ui| {
            for (status, reading_off) in STATUSES.into_iter().flat_map(|s| [(s, false), (s, true)]) {
                let sub = sub_line(ui, &lines(status, longest, reading_off), SUB_WIDTH - spare);
                let cut = sub.name.as_ref().is_some_and(|n| n.elided) || sub.rest.elided;
                assert!(!cut, "{status:?}, reading off {reading_off}");
            }
        });
    }

    #[test]
    fn the_data_line() {
        assert_eq!(data_line("16.23", Some(248)), "Patch 16.23 · 248 play styles");
        assert_eq!(data_line("16.23", Some(1)), "Patch 16.23 · 1 play style");
        assert_eq!(data_line("16.23", None), "Patch 16.23");
    }

    fn view_with(logs_on: bool, data: &str) -> View {
        View {
            status: Status::InLobby,
            champion: None,
            data: data.into(),
            logs_on,
            cleared: 0,
            reading_off: false,
            old_launcher: false,
        }
    }

    fn moved(at: Pos2) -> egui::Event {
        egui::Event::PointerMoved(at)
    }

    fn button(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// What one frame of `draw` painted.
    struct Painted {
        /// What a click asked for.
        action: Action,
        /// Quit's label: where its glyphs are, and its colour.
        quit: (egui::Rect, Color32),
        /// The gear: where its ink is, and its colour.
        gear: (egui::Rect, Color32),
        /// The keyboard's ring: its rect, or its circle's bounds.
        ring: Option<egui::Rect>,
        /// The data line: where it is, the text of each of its rows, and whether it was cut.
        data: (egui::Rect, Vec<String>, bool),
        /// Every text painted, where its glyphs are.
        all: Vec<(String, egui::Rect)>,
        /// The reading-off notice: where it is, its colour, whether it was cut, and the width it
        /// wraps at.
        notice: Option<(egui::Rect, Color32, bool, f32)>,
        /// The launcher notice: where it is, its colour, whether it was cut, and the width it wraps
        /// at.
        launcher: Option<(egui::Rect, Color32, bool, f32)>,
    }

    /// `draw` for `view` at `ppp` pixels per point, on one context: a frame to settle, then one frame
    /// for each of `events`; what the last one painted.
    fn painted(view: &View, ppp: f32, events: Vec<Vec<egui::Event>>) -> Painted {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut last = None;
        for evs in std::iter::once(Vec::new()).chain(events) {
            let mut action = Action::None;
            let frame = egui::RawInput { events: evs, ..input.clone() };
            let mut out = ctx.run_ui(frame, |ui| action = draw(ui, view));
            out.textures_delta.clear();
            let (mut quit, mut gear, mut ring, mut data) = (None, None::<(egui::Rect, Color32)>, None, None);
            let (mut all, mut notice, mut launcher) = (Vec::new(), None, None);
            let mut ink = |rect: egui::Rect, color: Color32| {
                gear = Some((gear.map_or(rect, |(g, _)| g.union(rect)), color));
            };
            for c in &out.shapes {
                match &c.shape {
                    Shape::Text(t) => {
                        // Where the glyphs are: a label in a right-to-left row is placed by its right edge.
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        let text = t.galley.text();
                        all.push((text.to_string(), rect));
                        if text == READING_OFF {
                            let color = t.galley.job.sections[0].format.color;
                            notice = Some((rect, color, t.galley.elided, t.galley.job.wrap.max_width));
                        }
                        if text == OLD_LAUNCHER {
                            let color = t.galley.job.sections[0].format.color;
                            launcher = Some((rect, color, t.galley.elided, t.galley.job.wrap.max_width));
                        }
                        if text.starts_with("Patch") {
                            let rows = t.galley.rows.iter().map(|r| r.text()).collect();
                            data = Some((rect, rows, t.galley.elided));
                        }
                        if text == "Quit" {
                            quit = Some((rect, t.override_text_color.unwrap_or(t.fallback_color)));
                        }
                    }
                    Shape::Circle(c) if c.stroke.width == theme::FOCUS_WIDTH => {
                        ring = Some(egui::Rect::from_center_size(c.center, Vec2::splat(2.0 * c.radius)));
                    }
                    Shape::Rect(r) if r.stroke.width == theme::FOCUS_WIDTH => ring = Some(r.rect),
                    // The gear: its ring, then its eight teeth.
                    Shape::Circle(c) if c.stroke.width > 0.0 => {
                        let outer = c.radius + c.stroke.width / 2.0;
                        ink(egui::Rect::from_center_size(c.center, Vec2::splat(2.0 * outer)), c.stroke.color);
                    }
                    Shape::LineSegment { points: [a, b], stroke } => {
                        let side = (*b - *a).normalized().rot90() * stroke.width / 2.0;
                        ink(
                            egui::Rect::from_points(&[*a + side, *a - side, *b + side, *b - side]),
                            stroke.color,
                        );
                    }
                    _ => {}
                }
            }
            last = Some(Painted {
                action,
                quit: quit.expect("Quit"),
                gear: gear.expect("the gear"),
                ring,
                data: data.expect("the data line"),
                all,
                notice,
                launcher,
            });
        }
        last.expect("a frame ran")
    }

    /// Quit's button: its label with the padding each side, the row's 30 points tall.
    fn quit_button(p: &Painted) -> egui::Rect {
        let label = p.quit.0;
        egui::Rect::from_center_size(
            label.center(),
            vec2(label.width() + 2.0 * theme::BUTTON_PAD.x, theme::BUTTON_ROW),
        )
    }

    #[test]
    fn the_gear_sits_level_with_the_wordmark_its_ink_ending_where_quit_s_text_does() {
        for ppp in [1.0, 1.5, 2.0] {
            let p = painted(&view_with(true, "Patch 16.24"), ppp, Vec::new());
            let (ink, color) = p.gear;
            assert_eq!(color, SUB, "at {ppp}: quiet at rest");
            assert!((ink.right() - 360.0).abs() <= 0.5, "at {ppp}: {ink:?}");
            assert!((ink.left() - 342.0).abs() <= 0.5, "at {ppp}: {ink:?}");
            assert!((ink.center().y - 36.0).abs() <= 0.5, "at {ppp}: {ink:?}");
            assert!((p.quit.0.right() - 360.0).abs() <= 1.0, "at {ppp}: Quit's text ends there too");
        }
    }

    #[test]
    fn the_gear_and_quit_stay_put_under_the_pointer_and_pressed_and_only_change_colour() {
        let view = view_with(true, "Patch 16.24");
        let rest = painted(&view, 1.0, Vec::new());
        for (name, at) in [("the gear", rest.gear.0.center()), ("Quit", rest.quit.0.center())] {
            let hovered = painted(&view, 1.0, vec![vec![moved(at)], Vec::new()]);
            let pressed = painted(&view, 1.0, vec![vec![moved(at), button(at, true)]]);
            for (state, p) in [("under the pointer", &hovered), ("pressed", &pressed)] {
                assert_eq!((p.gear.0, p.quit.0), (rest.gear.0, rest.quit.0), "{name} {state}: nothing moves");
            }
            let lit = |p: &Painted| if name == "Quit" { p.quit.1 } else { p.gear.1 };
            assert_eq!((lit(&rest), lit(&hovered), lit(&pressed)), (SUB, TEXT, TEXT), "{name}");
        }
    }

    #[test]
    fn a_click_or_tab_and_enter_on_the_gear_asks_for_options() {
        let view = view_with(true, "Patch 16.24");
        let c = painted(&view, 1.0, Vec::new()).gear.0.center();
        let click = |at: Pos2| {
            painted(&view, 1.0, vec![vec![moved(at), button(at, true)], vec![button(at, false)]]).action
        };
        assert_eq!(click(c), Action::Options);
        assert_eq!(click(c + vec2(14.0, 14.0)), Action::Options, "its 30-point square takes it");
        assert_eq!(click(c + vec2(22.0, 0.0)), Action::None, "past it, nothing");
        let keys = vec![vec![key(egui::Key::Tab)], Vec::new(), vec![key(egui::Key::Enter)]];
        assert_eq!(painted(&view, 1.0, keys).action, Action::Options, "Tab reaches it first");
    }

    #[test]
    fn tab_goes_to_the_gear_then_quit_with_a_ring_for_the_keyboard_only() {
        let view = view_with(true, "Patch 16.24");
        assert!(painted(&view, 1.0, Vec::new()).ring.is_none(), "none before a key");
        let p = painted(&view, 1.0, vec![vec![key(egui::Key::Tab)], Vec::new()]);
        let ring = p.ring.expect("a ring round the gear");
        assert!(ring.center().distance(p.gear.0.center()) < 0.5, "{ring:?}");
        assert!((ring.width() - 2.0 * (GEAR / 2.0 + theme::FOCUS_GAP)).abs() < 0.5, "{ring:?}");
        assert_eq!(p.gear.1, TEXT, "lit while it has the focus");
        let p = painted(
            &view,
            1.0,
            vec![vec![key(egui::Key::Tab)], Vec::new(), vec![key(egui::Key::Tab)], Vec::new()],
        );
        assert!(p.ring.expect("a ring round Quit").contains(p.quit.0.center()));
    }

    #[test]
    fn the_bottom_row_is_the_data_line_and_quit() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let p = painted(&view_with(true, "Patch 16.24 · 255 play styles"), ppp, Vec::new());
            let (text, rows, cut) = (p.data.0, p.data.1.len(), p.data.2);
            assert_eq!((rows, cut), (1, false), "at {ppp}: one row, whole");
            assert_eq!(text.left(), 28.0, "at {ppp}: at the text column's left");
            let quit = quit_button(&p);
            assert!(text.right() + DATA_GAP <= quit.left(), "at {ppp}: {text:?} reaches {quit:?}");
            assert!((text.center().y - quit.center().y).abs() <= 1.0, "at {ppp}: centred on the row");
            assert!((p.quit.0.right() - 360.0).abs() <= 1.0, "at {ppp}: Quit's text ends at 360");
            assert!(
                p.all.iter().all(|(t, _)| !["Clear logs", "Open logs"].contains(&t.as_str())),
                "at {ppp}: the logs are in Options"
            );
        }
    }

    #[test]
    fn the_widest_data_line_fits_its_two_rows_beside_quit_at_every_scale() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for data in ["Patch 16.24 · 9999 play styles", "Patch 16.24 · 9999 play styles · logs off"] {
                let p = painted(&view_with(true, data), ppp, Vec::new());
                let (text, rows, cut) = (p.data.0, p.data.1.len(), p.data.2);
                assert!(rows <= 2 && !cut, "{data} at {ppp}: {rows} rows, cut {cut}");
                // Two 14-point rows, snapped to whole pixels (28.8 points at 125 %), inside the row.
                assert!(text.height() <= theme::BUTTON_ROW, "{data} at {ppp}: {text:?}");
                assert!(text.right() + DATA_GAP <= quit_button(&p).left(), "{data} at {ppp}");
            }
        }
    }

    #[test]
    fn with_card_reading_off_fullscreen_is_blamed_on_the_overlay() {
        for name in [None, Some("Senna")] {
            let (on, off) =
                (lines(Status::SetBorderless, name, false), lines(Status::SetBorderless, name, true));
            assert_eq!(
                on.sub,
                "Augur can't see the cards in Fullscreen. Change it in League's Video settings."
            );
            assert_eq!(
                off.sub,
                "Augur's overlay can't show over Fullscreen. Change it in League's Video settings."
            );
            assert_eq!(
                (off.title, off.name, off.warn),
                (on.title, on.name, on.warn),
                "only the reason changes"
            );
            for status in STATUSES.into_iter().filter(|s| *s != Status::SetBorderless) {
                assert_eq!(lines(status, name, true), lines(status, name, false), "{status:?}");
            }
        }
    }

    #[test]
    fn with_card_reading_off_the_window_says_how_to_turn_it_on() {
        for status in STATUSES {
            for ppp in [1.0, 1.5] {
                let at = format!("{status:?} at {ppp}");
                let on = View {
                    status,
                    champion: Some("Nunu & Willump".into()),
                    ..view_with(true, "Patch 16.23")
                };
                assert!(painted(&on, ppp, Vec::new()).notice.is_none(), "{at}: reading on");
                let view = View { reading_off: true, ..on };
                let p = painted(&view, ppp, Vec::new());
                let (notice, color, cut, wrap) = p.notice.unwrap_or_else(|| panic!("{at}: the notice"));
                assert_eq!(
                    (color, cut, wrap),
                    (INK, false, SUB_WIDTH),
                    "{at}: whole, in the red ink, wrapped as the sub-line"
                );
                assert_eq!(notice.left(), 28.0, "{at}: at the text column's left");
                assert!(notice.width() <= SUB_WIDTH, "{at}: {notice:?}");
                // Under the status lines, and clear of the bottom row (Quit's button and the data
                // line).
                let sub = lines(status, view.champion.as_deref(), true).sub;
                let sub =
                    p.all.iter().find(|(t, _)| *t == sub).unwrap_or_else(|| panic!("{at}: the sub-line")).1;
                assert!(sub.bottom() <= notice.top(), "{at}: {sub:?} over {notice:?}");
                let row = quit_button(&p).top().min(p.data.0.top());
                assert!(notice.bottom() + NOTICE_GAP <= row + 0.5, "{at}: {notice:?} reaches {row}");
            }
        }
        // Segoe UI is wider or narrower than egui's font, so the notice has to fit 40 points short.
        with_ui(|ui| {
            let notice = theme::lines(ui, READING_OFF, fonts::ui(13.0), INK, SUB_WIDTH - 40.0, NOTICE_ROWS);
            assert!(!notice.elided, "{} rows", notice.rows.len());
        });
    }

    #[test]
    fn with_an_older_augur_exe_the_window_says_where_the_new_one_is() {
        for status in STATUSES {
            for ppp in [1.0, 1.5] {
                let at = format!("{status:?} at {ppp}");
                let on = View {
                    status,
                    champion: Some("Nunu & Willump".into()),
                    ..view_with(true, "Patch 16.23")
                };
                assert!(painted(&on, ppp, Vec::new()).launcher.is_none(), "{at}: today's launcher");
                let view = View { old_launcher: true, ..on };
                let p = painted(&view, ppp, Vec::new());
                let (notice, color, cut, wrap) = p.launcher.unwrap_or_else(|| panic!("{at}: the notice"));
                assert_eq!(
                    (color, cut, wrap),
                    (SUB, false, SUB_WIDTH),
                    "{at}: whole, quiet, wrapped as the sub-line"
                );
                assert_eq!(notice.left(), 28.0, "{at}: at the text column's left");
                assert!(notice.width() <= SUB_WIDTH, "{at}: {notice:?}");
                let sub = lines(status, view.champion.as_deref(), false).sub;
                let sub =
                    p.all.iter().find(|(t, _)| *t == sub).unwrap_or_else(|| panic!("{at}: the sub-line")).1;
                assert!(sub.bottom() <= notice.top(), "{at}: {sub:?} over {notice:?}");
                let row = quit_button(&p).top().min(p.data.0.top());
                assert!(notice.bottom() + NOTICE_GAP <= row + 0.5, "{at}: {notice:?} reaches {row}");
                // With card reading off as well: both, the reading-off one first, neither over the other.
                let both = painted(&View { reading_off: true, ..view.clone() }, ppp, Vec::new());
                let (reading, ..) = both.notice.unwrap_or_else(|| panic!("{at}: the reading-off notice"));
                let (launcher, _, cut, _) = both.launcher.unwrap_or_else(|| panic!("{at}: both"));
                assert!(!cut, "{at}: whole beside the other");
                assert!(reading.bottom() <= launcher.top(), "{at}: {reading:?} over {launcher:?}");
                let row = quit_button(&both).top().min(both.data.0.top());
                assert!(launcher.bottom() + NOTICE_GAP <= row + 0.5, "{at}: {launcher:?} reaches {row}");
            }
        }
        // Segoe UI is wider or narrower than egui's font: whole 40 points short, in three rows at most.
        with_ui(|ui| {
            let notice = theme::lines(ui, OLD_LAUNCHER, fonts::ui(13.0), SUB, SUB_WIDTH - 40.0, NOTICE_ROWS);
            assert!(!notice.elided && notice.rows.len() <= 3, "{} rows", notice.rows.len());
        });
    }
}
