//! The main window's part in a game. It gets out of the way once when a game starts. While it's
//! minimized it keeps the passes that open and close the spells window.
//!
//! Only egui's context, no window, so it's tested on Linux; `app.rs` calls it from the main window's
//! `logic`, which eframe runs before each of its passes and also while it runs none.

use egui::{Context, ViewportCommand, ViewportId};
use std::sync::mpsc;

/// Said once for each game the main window is minimized for, in augur.log and the game's log.
pub const MINIMIZED: &str = "Main window: minimized for the game";

/// Whether the main window minimizes for a game: once for each game started, never against you.
/// A window you restore mid-game stays as it is until the next game; one already minimized when a
/// game starts is left, and nothing is said.
#[derive(Debug, Default)]
pub struct GameMinimize {
    /// The games started this run that a pass has seen.
    seen: u64,
}

impl GameMinimize {
    /// At a pass that knows `games` have started this run, and whether the main window is
    /// `minimized`: whether to minimize it now. A game counts as seen from its first pass, minimized
    /// or not.
    pub fn due(&mut self, games: u64, minimized: bool) -> bool {
        if games == self.seen {
            return false;
        }
        self.seen = games;
        !minimized
    }
}

/// In the main window's `logic`: minimize it for a game that started, as `minimize` says, and say so
/// on `log`, which the game loop writes to its logs.
pub fn minimize_for_game(ctx: &Context, minimize: &mut GameMinimize, games: u64, log: &mpsc::Sender<String>) {
    let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
    if minimize.due(games, minimized) {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(true));
        let _ = log.send(MINIMIZED.into());
    }
}

/// Ask eframe for a pass of the main window, even while it's minimized. Its passes open and close
/// the spells window. eframe 0.38 skips them for a minimized window unless a child window counts as
/// visible. Today the overlay window always does (winit 0.30 never reports a window covered on
/// Windows), but this doesn't rely on that.
pub fn ask_for_a_pass(ctx: &Context) {
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
    ctx.request_repaint_of(ViewportId::ROOT);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::RawInput;

    /// One pass of the main window, `minimized` or not (`None`: unknown), with `games` started:
    /// the minimizes it sent the main window. egui's own first-pass theme command is left out.
    fn pass(
        ctx: &Context,
        minimize: &mut GameMinimize,
        games: u64,
        minimized: Option<bool>,
        log: &mpsc::Sender<String>,
    ) -> Vec<ViewportCommand> {
        let mut input = RawInput::default();
        input.viewports.entry(ViewportId::ROOT).or_default().minimized = minimized;
        let mut out = ctx.run_ui(input, |ui| minimize_for_game(ui.ctx(), minimize, games, log));
        // The first pass makes the font texture; nothing here paints it.
        out.textures_delta.clear();
        let sent = out.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default();
        sent.into_iter().filter(|c| matches!(c, ViewportCommand::Minimized(_))).collect()
    }

    #[test]
    fn a_game_minimizes_the_main_window_once_and_a_restore_mid_game_is_left() {
        let mut m = GameMinimize::default();
        assert!(!m.due(0, false), "no game yet");
        assert!(m.due(1, false), "a game started");
        assert!(!m.due(1, false), "restored mid-game: left as it is");
        assert!(!m.due(1, true), "minimized again by you: still nothing");
        assert!(m.due(2, false), "the next game: once again");
        assert!(!m.due(3, true), "already minimized when a game starts: nothing");
        assert!(!m.due(3, false), "restored later in that game: left");
    }

    #[test]
    fn the_main_window_is_sent_one_minimize_and_one_line_for_a_game() {
        let ctx = Context::default();
        let (log, said) = mpsc::channel();
        let mut m = GameMinimize::default();
        assert_eq!(pass(&ctx, &mut m, 0, Some(false), &log), vec![]);
        assert_eq!(pass(&ctx, &mut m, 1, Some(false), &log), vec![ViewportCommand::Minimized(true)]);
        // Before the window minimizes, or once you restore it: nothing more for this game.
        assert_eq!(pass(&ctx, &mut m, 1, Some(false), &log), vec![]);
        assert_eq!(said.try_iter().collect::<Vec<_>>(), vec!["Main window: minimized for the game"]);
        // A window that doesn't say whether it's minimized is minimized for the next game.
        assert_eq!(pass(&ctx, &mut m, 2, None, &log), vec![ViewportCommand::Minimized(true)]);
        assert_eq!(said.try_iter().count(), 1);
    }

    #[test]
    fn a_main_window_already_minimized_gets_nothing_and_nothing_is_said() {
        let ctx = Context::default();
        let (log, said) = mpsc::channel();
        let mut m = GameMinimize::default();
        assert_eq!(pass(&ctx, &mut m, 1, Some(true), &log), vec![]);
        assert_eq!(pass(&ctx, &mut m, 1, Some(false), &log), vec![], "restored mid-game");
        assert_eq!(said.try_iter().count(), 0);
    }

    #[test]
    fn with_no_pass_the_decision_reads_the_window_as_logic_sees_it() {
        let ctx = Context::default();
        let (log, said) = mpsc::channel();
        let mut m = GameMinimize::default();
        // As eframe calls `logic` while it runs no pass of the window: the minimizes it sent.
        let mut logic = |games, minimized| {
            let mut input = RawInput::default();
            input.viewports.entry(ViewportId::ROOT).or_default().minimized = Some(minimized);
            let out = ctx.run_logic(&input, |ctx| minimize_for_game(ctx, &mut m, games, &log));
            let sent = out.viewport_commands.get(&ViewportId::ROOT).cloned().unwrap_or_default();
            sent.into_iter().filter(|c| matches!(c, ViewportCommand::Minimized(_))).collect::<Vec<_>>()
        };
        assert_eq!(logic(1, true), vec![], "already minimized: left");
        assert_eq!(logic(1, false), vec![], "restored later in that game: left");
        assert_eq!(logic(2, false), vec![ViewportCommand::Minimized(true)], "the next game");
        assert_eq!(said.try_iter().collect::<Vec<_>>(), vec![MINIMIZED]);
    }

    #[test]
    fn a_pass_is_asked_for_even_while_the_main_window_is_minimized() {
        let ctx = Context::default();
        let mut input = RawInput::default();
        input.viewports.entry(ViewportId::ROOT).or_default().minimized = Some(true);
        // As eframe calls `logic` while it runs no pass of the window.
        let out = ctx.run_logic(&input, ask_for_a_pass);
        assert_eq!(
            out.viewport_commands.get(&ViewportId::ROOT),
            Some(&vec![ViewportCommand::RequestPaintWhileHidden])
        );
        assert!(ctx.has_requested_repaint_for(&ViewportId::ROOT));
    }
}
