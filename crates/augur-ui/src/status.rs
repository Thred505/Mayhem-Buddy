//! The main window: the brush wordmark, what Augur is doing (brush-lettered, with your champion in
//! red ink), how to turn card reading on when it's off, the data it uses, and its buttons. Status
//! only: picks and cards belong to the overlay, and the spells to their own window beside the
//! League client.

use crate::theme::{self, BUTTON, BUTTON_TEXT, DATA, INK, MAIN_WIDTH, SUB, TEXT};
use crate::{brand, fonts};
use augur_core::game::Status;
use egui::epaint::TextShape;
use egui::{Align, Color32, Galley, Layout, Pos2, RichText, Sense, Shape, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

/// The sub-line's width: it wraps 14 points short of the 344-point text column, so a long line
/// ends clear of the window's right edge.
const SUB_WIDTH: f32 = 330.0;
/// The least space between the data line and the buttons, on top of the row's 6-point spacing
/// between items.
const DATA_GAP: f32 = 12.0;
/// A button's padding: 12 points each side of its label, 4 above and below.
const BUTTON_PAD: Vec2 = vec2(12.0, 4.0);
/// The data line's row height: two rows fit the buttons' 30-point row in any 12-point face.
const DATA_ROW: f32 = 14.0;
/// Under the status lines while Windows has no English OCR (`View::reading_off`): how to turn card
/// reading on.
pub const READING_OFF: &str = "Card reading needs Windows' English language pack: Settings → Time & language → \
    Language → add English (United States), then restart Augur.";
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
    /// The logs are on, so there's something to clear: the row has Clear logs.
    pub logs_on: bool,
    /// How many times the game loop has cleared the logs this run: the row says "Logs cleared"
    /// when it goes up.
    pub cleared: u32,
    /// Windows has no English OCR, so Augur doesn't read the cards this run: the window says how
    /// to turn it on.
    pub reading_off: bool,
}

/// What the bottom row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Clear logs (while the logs are on), Open logs, Quit.
    Buttons,
    /// "Delete all logs?" Yes / No, after a click on Clear logs.
    Asking,
    /// "Logs cleared", for a moment after the game loop has cleared them.
    Cleared,
}

/// What a click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    OpenLogs,
    Quit,
    /// Clear logs: ask first.
    ClearLogs,
    ClearYes,
    ClearNo,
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

/// The width the resting buttons take at the row's right, with the row's 6-point spacing after
/// each. The data line's room is the rest in every row, so it never moves or wraps differently
/// when the row changes. `clear` counts Clear logs.
fn reserve(ui: &Ui, clear: bool) -> f32 {
    let labels: &[&str] = if clear { &["Quit", "Open logs", "Clear logs"] } else { &["Quit", "Open logs"] };
    labels
        .iter()
        .map(|l| {
            ui.painter().layout_no_wrap((*l).into(), fonts::ui(13.0), SUB).size().x + 2.0 * BUTTON_PAD.x + 6.0
        })
        .sum()
}

/// Paint the main window's content, with `row` along its bottom.
pub fn draw(ui: &mut Ui, view: &View, row: Row) -> Action {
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
        // How to turn card reading on, for the whole run: the window keeps one height.
        if view.reading_off {
            // A step apart from the sub-line, so it reads as a line of its own.
            ui.add_space(4.0);
            let notice =
                theme::lines(ui, READING_OFF, fonts::ui(13.0), INK, width.min(SUB_WIDTH), NOTICE_ROWS);
            let (rect, _) = ui.allocate_exact_size(vec2(width, notice.size().y), Sense::hover());
            ui.painter().galley(rect.min, notice, INK);
            ui.add_space(NOTICE_GAP);
        }
        ui.allocate_ui_with_layout(vec2(width, 30.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            ui.spacing_mut().button_padding = BUTTON_PAD;
            let row_rect = ui.max_rect();
            // Quiet: text only, like Quit. Filled: like Open logs.
            let quiet = |ui: &mut Ui, label: &str| {
                let b =
                    egui::Button::new(RichText::new(label).font(fonts::ui(13.0))).min_size(vec2(0.0, 30.0));
                ui.scope(|ui| theme::button_look(ui, Color32::TRANSPARENT, SUB).add(b)).inner.clicked()
            };
            let filled = |ui: &mut Ui, label: &str| {
                let b = egui::Button::new(RichText::new(label).font(fonts::ui(13.0)))
                    .corner_radius(6.0)
                    .min_size(vec2(0.0, 30.0));
                ui.scope(|ui| theme::button_look(ui, BUTTON, BUTTON_TEXT).add(b)).inner.clicked()
            };
            // Plain words in the row: no button, and not selectable (no I-beam, no highlight).
            let words = |ui: &mut Ui, text: &str, color: Color32| {
                ui.add(
                    egui::Label::new(RichText::new(text).font(fonts::ui(13.0)).color(color))
                        .selectable(false),
                );
            };
            match row {
                Row::Buttons => {
                    if quiet(ui, "Quit") {
                        action = Action::Quit;
                    }
                    if filled(ui, "Open logs") {
                        action = Action::OpenLogs;
                    }
                    if view.logs_on && quiet(ui, "Clear logs") {
                        action = Action::ClearLogs;
                    }
                }
                // Right-aligned: No where Quit was, Yes where Open logs was, and the question, no
                // button, where Clear logs was. Under ids of their own, so a press, or the keyboard's
                // focus, never carries from No to Quit or from Yes to Open logs.
                Row::Asking => {
                    ui.push_id("asking", |ui| {
                        if quiet(ui, "No") {
                            action = Action::ClearNo;
                        }
                        if filled(ui, "Yes") {
                            action = Action::ClearYes;
                        }
                        words(ui, "Delete all logs?", TEXT);
                    });
                }
                Row::Cleared => {
                    ui.add_space(BUTTON_PAD.x);
                    words(ui, "Logs cleared", SUB);
                }
            }
            // The data line left of the buttons, centred on their row: it wraps to a second row
            // rather than reach them. Its room is the resting buttons' (`reserve`) in every row; the
            // asking and cleared rows only come while the logs are on, and are drawn as narrower than
            // three buttons even if asked for without.
            let clear = view.logs_on || row != Row::Buttons;
            let room = (row_rect.width() - reserve(ui, clear) - DATA_GAP).max(0.0);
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
            ui.painter().galley(pos2(row_rect.left(), row_rect.center().y - data.size().y / 2.0), data, DATA);
        });
    });
    action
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

    /// The buttons' labels and the Open logs ground as painted in a frame with the pointer at
    /// `pointer`, after the frames before it on `ctx`: where each is, and its colour.
    fn painted_buttons(ctx: &egui::Context, pointer: Option<Pos2>) -> Vec<(String, egui::Rect, Color32)> {
        let view = View {
            status: Status::InLobby,
            champion: None,
            data: "Patch 16.23".into(),
            logs_on: true,
            cleared: 0,
            reading_off: false,
        };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
            ..Default::default()
        };
        input.events.push(match pointer {
            Some(p) => egui::Event::PointerMoved(p),
            None => egui::Event::PointerGone,
        });
        let mut out = ctx.run_ui(input, |ui| {
            draw(ui, &view, Row::Buttons);
        });
        out.textures_delta.clear();
        let mut found = Vec::new();
        for clipped in &out.shapes {
            match &clipped.shape {
                Shape::Text(t) if ["Clear logs", "Open logs", "Quit"].contains(&t.galley.text()) => {
                    let color = t.fallback_color;
                    found.push((
                        t.galley.text().to_string(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                        color,
                    ));
                }
                Shape::Rect(r) if r.fill.a() > 0 && r.rect.height() <= 30.5 => {
                    found.push(("ground".into(), r.rect, r.fill));
                }
                _ => {}
            }
        }
        found
    }

    /// Where each is, without its colour.
    fn places(painted: &[(String, egui::Rect, Color32)]) -> Vec<(String, egui::Rect)> {
        painted.iter().map(|(name, rect, _)| (name.clone(), *rect)).collect()
    }

    #[test]
    fn the_buttons_stay_put_under_the_pointer_and_only_change_colour() {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        painted_buttons(&ctx, None);
        let rest = painted_buttons(&ctx, None);
        assert_eq!(rest.len(), 4, "three labels and the Open logs ground: {rest:?}");
        for (name, rect, _) in rest.clone() {
            if name == "ground" {
                continue;
            }
            for _ in 0..2 {
                painted_buttons(&ctx, Some(rect.center()));
            }
            let hovered = painted_buttons(&ctx, Some(rect.center()));
            assert_eq!(places(&hovered), places(&rest), "hovering {name}");
            assert_ne!(hovered, rest, "hovering {name} changes a colour");
        }
        // Pressed too: down on each button, nothing moves.
        for (name, rect, _) in rest.clone() {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(rect.center()));
            input.events.push(egui::Event::PointerButton {
                pos: rect.center(),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            let view = View {
                status: Status::InLobby,
                champion: None,
                data: "Patch 16.23".into(),
                logs_on: true,
                cleared: 0,
                reading_off: false,
            };
            let mut out = ctx.run_ui(input, |ui| {
                draw(ui, &view, Row::Buttons);
            });
            out.textures_delta.clear();
            let pressed = painted_buttons(&ctx, Some(rect.center()));
            assert_eq!(places(&pressed), places(&rest), "pressing {name}");
        }
        painted_buttons(&ctx, None);
        assert_eq!(painted_buttons(&ctx, None), rest, "and after the pointer leaves");
    }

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

    /// The data line's text and the Open logs ground as painted, at `ppp` pixels per point.
    fn data_and_button(data: &str, ppp: f32) -> (egui::Rect, usize, egui::Rect) {
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        let view = View {
            status: Status::InLobby,
            champion: Some("Nunu & Willump".into()),
            data: data.into(),
            logs_on: false,
            cleared: 0,
            reading_off: false,
        };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut found = (None, None);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                draw(ui, &view, Row::Buttons);
            });
            out.textures_delta.clear();
            for c in &out.shapes {
                match &c.shape {
                    Shape::Text(t) if t.galley.text().starts_with("Patch") => {
                        found.0 =
                            Some((egui::Rect::from_min_size(t.pos, t.galley.size()), t.galley.rows.len()));
                    }
                    Shape::Rect(r) if r.fill == BUTTON => found.1 = Some(r.rect),
                    _ => {}
                }
            }
        }
        let ((text, rows), ground) = (found.0.expect("the data line"), found.1.expect("Open logs"));
        (text, rows, ground)
    }

    #[test]
    fn the_data_line_sits_left_on_the_button_row_and_never_reaches_open_logs() {
        for ppp in [1.0, 1.5] {
            for (data, rows) in [("Patch 16.23", 1), ("Patch 16.23 · 9999 play styles · logs off", 2)] {
                let (text, got, ground) = data_and_button(data, ppp);
                assert_eq!(got, rows, "{data} at {ppp}: wraps rather than cuts");
                assert_eq!(text.left(), 28.0, "{data} at {ppp}: at the text column's left");
                assert!(
                    text.right() + DATA_GAP <= ground.left(),
                    "{data} at {ppp}: {text:?} reaches {ground:?}"
                );
                // Two rows of 14 points: the row holds them in any font of this size.
                assert!(text.height() <= 2.0 * DATA_ROW + 0.5, "{data} at {ppp}: {text:?}");
                assert!(
                    (text.center().y - ground.center().y).abs() <= 1.0,
                    "{data} at {ppp}: centred on the row"
                );
                assert!(
                    text.top() >= ground.top() - 0.5 && text.bottom() <= ground.bottom() + 0.5,
                    "{data} at {ppp}"
                );
            }
        }
    }

    /// Every name the bottom row can paint.
    const ROW_NAMES: [&str; 7] =
        ["Clear logs", "Open logs", "Quit", "Delete all logs?", "Yes", "No", "Logs cleared"];

    /// What one frame of `draw` painted.
    struct Painted {
        /// What a click asked for.
        action: Action,
        /// The bottom row's texts, where their glyphs are, in paint order.
        texts: Vec<(String, egui::Rect)>,
        /// The filled grounds (Open logs or Yes).
        grounds: Vec<egui::Rect>,
        /// The data line: where it is, the text of each of its rows, and whether it was cut.
        data: (egui::Rect, Vec<String>, bool),
        /// Every text painted, where its glyphs are.
        all: Vec<(String, egui::Rect)>,
        /// The reading-off notice: where it is, its colour, whether it was cut, and the width it
        /// wraps at.
        notice: Option<(egui::Rect, Color32, bool, f32)>,
    }

    /// `draw` for `view` in `row` at `ppp` pixels per point: a frame to settle, then one frame for
    /// each of `events`; what the last one painted.
    fn painted(view: &View, row: Row, ppp: f32, events: Vec<Vec<egui::Event>>) -> Painted {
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
            let mut out = ctx.run_ui(frame, |ui| action = draw(ui, view, row));
            out.textures_delta.clear();
            let (mut texts, mut grounds, mut data) = (Vec::new(), Vec::new(), None);
            let (mut all, mut notice) = (Vec::new(), None);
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
                        if text.starts_with("Patch") {
                            let rows = t.galley.rows.iter().map(|r| r.text()).collect();
                            data = Some((rect, rows, t.galley.elided));
                        } else if ROW_NAMES.contains(&text) {
                            texts.push((text.to_string(), rect));
                        }
                    }
                    Shape::Rect(r) if r.fill == BUTTON => grounds.push(r.rect),
                    _ => {}
                }
            }
            last = Some(Painted { action, texts, grounds, data: data.expect("the data line"), all, notice });
        }
        last.expect("a frame ran")
    }

    fn view_with(logs_on: bool, data: &str) -> View {
        View {
            status: Status::InLobby,
            champion: None,
            data: data.into(),
            logs_on,
            cleared: 0,
            reading_off: false,
        }
    }

    fn names(p: &Painted) -> Vec<&str> {
        p.texts.iter().map(|(t, _)| t.as_str()).collect()
    }

    fn rect_of(p: &Painted, label: &str) -> egui::Rect {
        p.texts.iter().find(|(t, _)| t == label).unwrap_or_else(|| panic!("{label} is drawn")).1
    }

    /// A click on `label`'s centre: moved there and pressed, then let go.
    fn click_on(view: &View, row: Row, label: &str) -> Action {
        let at = rect_of(&painted(view, row, 1.0, Vec::new()), label).center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        painted(view, row, 1.0, vec![vec![egui::Event::PointerMoved(at), button(true)], vec![button(false)]])
            .action
    }

    #[test]
    fn clear_logs_shows_only_while_the_logs_are_on() {
        let on = painted(&view_with(true, "Patch 16.23"), Row::Buttons, 1.0, Vec::new());
        assert_eq!(names(&on), ["Quit", "Open logs", "Clear logs"]);
        let off = painted(&view_with(false, "Patch 16.23"), Row::Buttons, 1.0, Vec::new());
        assert_eq!(names(&off), ["Quit", "Open logs"], "with the logs off, today's row");
        assert_eq!(click_on(&view_with(true, "Patch 16.23"), Row::Buttons, "Clear logs"), Action::ClearLogs);
    }

    #[test]
    fn the_asking_row_has_the_question_yes_and_no_and_nothing_else() {
        let view = view_with(true, "Patch 16.23");
        let asking = painted(&view, Row::Asking, 1.0, Vec::new());
        assert_eq!(names(&asking), ["No", "Yes", "Delete all logs?"]);
        assert_eq!(asking.grounds.len(), 1, "only Yes is filled");
        assert!(asking.grounds[0].contains(rect_of(&asking, "Yes").center()));
        assert_eq!(click_on(&view, Row::Asking, "Yes"), Action::ClearYes);
        assert_eq!(click_on(&view, Row::Asking, "No"), Action::ClearNo);
        assert_eq!(
            click_on(&view, Row::Asking, "Delete all logs?"),
            Action::None,
            "the question is no button"
        );
    }

    #[test]
    fn a_second_click_where_clear_logs_was_never_says_yes() {
        let view = view_with(true, "Patch 16.23 · 255 play styles");
        for ppp in [1.0, 1.5, 2.0] {
            // Clear logs' button: its label with the padding each side, the row's 30 points tall.
            let label = rect_of(&painted(&view, Row::Buttons, ppp, Vec::new()), "Clear logs");
            let clear =
                egui::Rect::from_center_size(label.center(), vec2(label.width() + 2.0 * BUTTON_PAD.x, 30.0));
            let yes = painted(&view, Row::Asking, ppp, Vec::new()).grounds[0];
            assert!(!yes.intersects(clear), "at {ppp}: Yes {yes:?} under Clear logs {clear:?}");
        }
    }

    #[test]
    fn the_cleared_row_says_so_and_has_no_buttons() {
        let cleared = painted(&view_with(true, "Patch 16.23"), Row::Cleared, 1.0, Vec::new());
        assert_eq!(names(&cleared), ["Logs cleared"]);
        assert!(cleared.grounds.is_empty());
    }

    #[test]
    fn the_data_line_never_moves_or_rewraps_when_the_row_changes() {
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for data in ["Patch 16.23", "Patch 16.23 · 255 play styles", "Patch 16.24 · 9999 play styles"] {
                let view = view_with(true, data);
                // Where it is, each row's text, and whether it was cut: all the same in every row.
                let rest = painted(&view, Row::Buttons, ppp, Vec::new()).data;
                assert_eq!(
                    rest.1.len(),
                    if data == "Patch 16.23" { 1 } else { 2 },
                    "{data} at {ppp}: {rest:?}"
                );
                for row in [Row::Asking, Row::Cleared] {
                    assert_eq!(painted(&view, row, ppp, Vec::new()).data, rest, "{data} at {ppp}: {row:?}");
                }
            }
        }
    }

    #[test]
    fn with_clear_logs_the_widest_data_line_fits_its_two_rows_in_every_row_and_scale() {
        let data = "Patch 16.24 · 9999 play styles";
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for row in [Row::Buttons, Row::Asking, Row::Cleared] {
                let p = painted(&view_with(true, data), row, ppp, Vec::new());
                let (text, rows, cut) = (p.data.0, p.data.1.len(), p.data.2);
                assert!(rows <= 2 && !cut, "{row:?} at {ppp}: {rows} rows, cut {cut}");
                // Two 14-point rows, snapped to whole pixels (28.8 points at 125 %), inside the 30-point row.
                assert!(text.height() <= 30.0, "{row:?} at {ppp}: {text:?}");
                // The row's first control: a button's ground starts its padding left of the label, and a
                // plain label starts at its text.
                let first = p
                    .texts
                    .iter()
                    .map(|(name, r)| match name.as_str() {
                        "Delete all logs?" | "Logs cleared" => r.left(),
                        _ => r.left() - BUTTON_PAD.x,
                    })
                    .fold(f32::MAX, f32::min);
                assert!(text.right() + DATA_GAP <= first, "{row:?} at {ppp}: {text:?} reaches {first}");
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
                assert!(painted(&on, Row::Buttons, ppp, Vec::new()).notice.is_none(), "{at}: reading on");
                let view = View { reading_off: true, ..on };
                let p = painted(&view, Row::Buttons, ppp, Vec::new());
                let (notice, color, cut, wrap) = p.notice.unwrap_or_else(|| panic!("{at}: the notice"));
                assert_eq!(
                    (color, cut, wrap),
                    (INK, false, SUB_WIDTH),
                    "{at}: whole, in the red ink, wrapped as the sub-line"
                );
                assert_eq!(notice.left(), 28.0, "{at}: at the text column's left");
                assert!(notice.width() <= SUB_WIDTH, "{at}: {notice:?}");
                // Under the status lines, and clear of the bottom row (the Open logs ground and the
                // data line).
                let sub = lines(status, view.champion.as_deref(), true).sub;
                let sub =
                    p.all.iter().find(|(t, _)| *t == sub).unwrap_or_else(|| panic!("{at}: the sub-line")).1;
                assert!(sub.bottom() <= notice.top(), "{at}: {sub:?} over {notice:?}");
                let row = p.grounds[0].top().min(p.data.0.top());
                assert!(notice.bottom() + NOTICE_GAP <= row + 0.5, "{at}: {notice:?} reaches {row}");
            }
        }
        // Segoe UI is wider or narrower than egui's font, so the notice has to fit 40 points short.
        with_ui(|ui| {
            let notice = theme::lines(ui, READING_OFF, fonts::ui(13.0), INK, SUB_WIDTH - 40.0, NOTICE_ROWS);
            assert!(!notice.elided, "{} rows", notice.rows.len());
        });
    }
}
