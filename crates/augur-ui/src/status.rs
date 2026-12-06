//! The main window: the brush wordmark, what Augur is doing (brush-lettered, with your champion in
//! red ink), the data it uses, and two buttons. Status only: picks and cards belong to the overlay,
//! and the spells to their own window beside the League client.

use crate::theme::{self, BUTTON, BUTTON_TEXT, DATA, INK, MAIN_WIDTH, SUB, TEXT};
use crate::{brand, fonts};
use augur_core::game::Status;
use egui::epaint::TextShape;
use egui::{Align, Color32, Galley, Layout, Pos2, RichText, Sense, Shape, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

/// The sub-line's width: it wraps 14 points short of the 344-point text column, so a long line
/// ends clear of the window's right edge.
const SUB_WIDTH: f32 = 330.0;
/// The least space between the data line and the Open logs button, on top of the row's 6-point
/// spacing between items.
const DATA_GAP: f32 = 12.0;
/// The data line's row height: two rows fit the buttons' 30-point row in any 12-point face.
const DATA_ROW: f32 = 14.0;

/// Everything the main window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub status: Status,
    /// Your champion's name, once the game says.
    pub champion: Option<String>,
    /// "Patch 16.23 · 248 play styles", with " · logs off" when they are.
    pub data: String,
}

/// What a click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    OpenLogs,
    Quit,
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
pub fn lines(status: Status, champion: Option<&str>) -> Lines {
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

/// Paint the main window's content.
pub fn draw(ui: &mut Ui, view: &View) -> Action {
    let (pad_x, pad_top, pad_bottom) = (28.0, 10.0, 22.0);
    let width = MAIN_WIDTH - 2.0 * pad_x;
    let text = lines(view.status, view.champion.as_deref());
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
        ui.allocate_ui_with_layout(vec2(width, 30.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            ui.spacing_mut().button_padding = vec2(12.0, 4.0);
            let quit =
                egui::Button::new(RichText::new("Quit").font(fonts::ui(13.0))).min_size(vec2(0.0, 30.0));
            if ui.scope(|ui| button_look(ui, Color32::TRANSPARENT, SUB).add(quit)).inner.clicked() {
                action = Action::Quit;
            }
            let logs = egui::Button::new(RichText::new("Open logs").font(fonts::ui(13.0)))
                .corner_radius(6.0)
                .min_size(vec2(0.0, 30.0));
            if ui.scope(|ui| button_look(ui, BUTTON, BUTTON_TEXT).add(logs)).inner.clicked() {
                action = Action::OpenLogs;
            }
            // The data line left of the buttons, centred on their row: it wraps to a second row
            // rather than reach Open logs.
            let (row, left) = (ui.max_rect(), ui.available_rect_before_wrap());
            let room = (left.right() - row.left() - DATA_GAP).max(0.0);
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
            ui.painter().galley(pos2(row.left(), row.center().y - data.size().y / 2.0), data, DATA);
        });
    });
    action
}

/// A button's look in `ui`: `ground` and `label` at rest; under the pointer, and pressed, a
/// lighter ground and the bright text colour. No outline and no growth in any state: egui makes
/// room for those, and a button that changes them moves the buttons beside it in their row. Give a
/// button this look in a scope of its own, and leave its fill, stroke and text colour unset.
pub(crate) fn button_look(ui: &mut Ui, ground: Color32, label: Color32) -> &mut Ui {
    let lighter = |c: Color32, by: u8| {
        if c.a() == 0 {
            c
        } else {
            Color32::from_rgb(c.r().saturating_add(by), c.g().saturating_add(by), c.b().saturating_add(by))
        }
    };
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, ground, label) in [
        (&mut widgets.inactive, ground, label),
        (&mut widgets.hovered, lighter(ground, 10), TEXT),
        (&mut widgets.active, lighter(ground, 20), TEXT),
    ] {
        (state.bg_stroke, state.expansion) = (egui::Stroke::NONE, 0.0);
        (state.weak_bg_fill, state.bg_fill, state.fg_stroke.color) = (ground, ground, label);
    }
    ui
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
        let view = View { status: Status::InLobby, champion: None, data: "Patch 16.23".into() };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
            ..Default::default()
        };
        input.events.push(match pointer {
            Some(p) => egui::Event::PointerMoved(p),
            None => egui::Event::PointerGone,
        });
        let mut out = ctx.run_ui(input, |ui| {
            draw(ui, &view);
        });
        out.textures_delta.clear();
        let mut found = Vec::new();
        for clipped in &out.shapes {
            match &clipped.shape {
                Shape::Text(t) if ["Open logs", "Quit"].contains(&t.galley.text()) => {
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
        assert_eq!(rest.len(), 3, "two labels and the Open logs ground: {rest:?}");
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
            let view = View { status: Status::InLobby, champion: None, data: "Patch 16.23".into() };
            let mut out = ctx.run_ui(input, |ui| {
                draw(ui, &view);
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
                    let sub = sub_line(ui, &lines(status, name), SUB_WIDTH - spare);
                    let cut = sub.name.as_ref().is_some_and(|n| n.elided) || sub.rest.elided;
                    assert!(!cut, "{name:?}, {status:?}");
                }
            }
        });
    }

    #[test]
    fn a_name_too_long_for_its_row_never_cuts_the_rest_of_the_line() {
        let long = "Heimerdinger".repeat(3);
        with_ui(|ui| {
            for status in [Status::InGame, Status::ReadingCards] {
                let text = lines(status, Some(&long));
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
        let lines_for = |s| lines(s, Some("Senna"));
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
        let l = lines(Status::InGame, None);
        assert_eq!((l.name, l.sub.as_str()), (None, "Your champion · watching for picks"));
    }

    #[test]
    fn the_sub_line_fits_beside_the_longest_name() {
        // Segoe UI is wider or narrower than egui's font, so everything has to fit 40 points short.
        let spare = 40.0;
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let longest = pack.champions.iter().map(|c| c.name.as_str()).max_by_key(|n| n.chars().count());
        with_ui(|ui| {
            for status in STATUSES {
                let sub = sub_line(ui, &lines(status, longest), SUB_WIDTH - spare);
                assert!(!sub.name.as_ref().is_some_and(|n| n.elided) && !sub.rest.elided, "{status:?}");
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
        let view =
            View { status: Status::InLobby, champion: Some("Nunu & Willump".into()), data: data.into() };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(MAIN_WIDTH, 400.0))),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut found = (None, None);
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                draw(ui, &view);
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
}
