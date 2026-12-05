//! The main window: the brush wordmark, what Augur is doing (brush-lettered, with your champion in
//! red ink), the data it uses, and two buttons. Status only: picks and cards belong to the overlay.

use crate::theme::{self, BUTTON, BUTTON_TEXT, DATA, INK, MAIN_WIDTH, SUB, TEXT};
use crate::{brand, fonts};
use augur_core::game::Status;
use egui::epaint::TextShape;
use egui::{Align, Color32, Galley, Layout, Pos2, RichText, Sense, Shape, Ui, vec2};
use std::sync::Arc;

/// The sub-line wraps at this width, 14 points inside the 344-point column, as in the window's mock.
const SUB_WIDTH: f32 = 330.0;

/// Everything the main window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub status: Status,
    /// Your champion's name, once the game says.
    pub champion: Option<String>,
    /// "Data 16.23 · Play styles v1".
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

/// "Data 16.23 · Play styles v1", or "Data 16.23" before a play-style list is loaded.
pub fn data_line(patch: &str, styles_version: Option<u64>) -> String {
    match styles_version {
        Some(v) => format!("Data {patch} · Play styles v{v}"),
        None => format!("Data {patch}"),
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
        // The sub-line: your champion brush-lettered in ink, then the rest on the same baseline.
        let (area, _) = ui.allocate_exact_size(vec2(width, 39.0), Sense::hover());
        let max = width.min(SUB_WIDTH);
        let (mut x, mut top) = (area.min.x, area.min.y);
        if let Some(name) = &text.name {
            let galley = theme::lines(ui, name, fonts::brush(22.0), INK, max * 0.6, 1);
            let name_base = baseline(&galley);
            x += galley.size().x + 6.0;
            brushed(ui, galley, area.min, INK, 2.0);
            let probe = ui.painter().layout_no_wrap("·".into(), fonts::ui(14.0), SUB);
            top += name_base - baseline(&probe);
        }
        let rows = if text.name.is_some() { 1 } else { 2 };
        let sub = theme::lines(ui, &text.sub, fonts::ui(14.0), SUB, max - (x - area.min.x), rows);
        ui.painter().galley(egui::pos2(x, top), sub, SUB);
        ui.add_space(26.0);
        let data = theme::lines(ui, &view.data, fonts::ui(12.0), DATA, width, 1);
        let (rect, _) = ui.allocate_exact_size(vec2(width, data.size().y), Sense::hover());
        ui.painter().galley(rect.min, data, DATA);
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(vec2(width, 30.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            let quit = egui::Button::new(RichText::new("Quit").font(fonts::ui(13.0)).color(SUB))
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(0.0, 30.0));
            if ui.add(quit).clicked() {
                action = Action::Quit;
            }
            let logs = egui::Button::new(RichText::new("Open logs").font(fonts::ui(13.0)).color(BUTTON_TEXT))
                .fill(BUTTON)
                .stroke(egui::Stroke::NONE)
                .corner_radius(6.0)
                .min_size(vec2(0.0, 30.0));
            if ui.add(logs).clicked() {
                action = Action::OpenLogs;
            }
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_data_line() {
        assert_eq!(data_line("16.23", Some(1)), "Data 16.23 · Play styles v1");
        assert_eq!(data_line("16.23", None), "Data 16.23");
    }
}
