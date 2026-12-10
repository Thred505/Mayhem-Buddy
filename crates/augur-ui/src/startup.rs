//! The startup window: "Checking for updates…", then "Updating game data…" with the step in
//! progress, then it hands over to the main window. Offline it says so and continues after 3 s.
//! The state here is pure (times are passed in); `draw` paints it.

use crate::theme::{self, BUTTON, BUTTON_TEXT, INK, STARTUP_WIDTH, SUB, TEXT};
use crate::{brand, fonts};
use egui::{Align, Layout, RichText, Sense, Ui, vec2};
use std::time::{Duration, Instant};

/// Shown at least this long, so a quick check doesn't flash the window.
pub const MIN_SHOWN: Duration = Duration::from_secs(1);
/// After a failed check, continue on our own after this long.
pub const OFFLINE_WAIT: Duration = Duration::from_secs(3);
/// Just after an update, shown at least this long, so "Updated to v…" can be read.
pub const UPDATED_SHOWN: Duration = Duration::from_millis(2500);

pub use augur_core::update::Progress;

/// How the update ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Finish {
    Done,
    /// Nothing could be checked; the saved data (from this patch) is used.
    Offline {
        saved_patch: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Startup {
    shown_at: Instant,
    progress: Progress,
    finished: Option<(Finish, Instant)>,
    skipped: bool,
    /// "v0.5.0" when the launcher has just updated the app to it.
    updated_to: Option<String>,
    /// "v0.6.6" when the launcher holds that version back: it didn't start here.
    held_back: Option<String>,
}

/// The window's text for one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub status: String,
    pub detail: String,
    /// Step bar fill, 0 to 1, while downloading.
    pub bar: Option<f32>,
    /// "Use saved data" while working, "Continue" when offline.
    pub button: &'static str,
    /// The button is text only, without a fill: "Use saved data" is, "Continue" isn't.
    pub quiet: bool,
}

impl Startup {
    pub fn new(now: Instant) -> Startup {
        Startup {
            shown_at: now,
            progress: Progress::Checking,
            finished: None,
            skipped: false,
            updated_to: None,
            held_back: None,
        }
    }

    /// The launcher has just updated the app to `version` ("v0.5.0"): the sub-line says so while the
    /// window checks, and the window stays up a little longer.
    pub fn updated_to(mut self, version: Option<String>) -> Startup {
        self.updated_to = version;
        self
    }

    /// The launcher holds `version` ("v0.6.6") back, as it didn't start here: the sub-line says so
    /// while the window checks, and the window stays up a little longer.
    pub fn held_back(mut self, version: Option<String>) -> Startup {
        self.held_back = version;
        self
    }

    pub fn progress(&mut self, p: Progress) {
        self.progress = p;
    }

    pub fn finish(&mut self, f: Finish, now: Instant) {
        self.finished = Some((f, now));
    }

    /// "Use saved data" or "Continue": go to the main window now.
    pub fn skip(&mut self) {
        self.skipped = true;
    }

    /// Whether the main window should take over.
    pub fn done(&self, now: Instant) -> bool {
        match &self.finished {
            _ if self.skipped => true,
            Some((Finish::Done, _)) => {
                let said = self.updated_to.is_some() || self.held_back.is_some();
                now >= self.shown_at + if said { UPDATED_SHOWN } else { MIN_SHOWN }
            }
            Some((Finish::Offline { .. }, at)) => now >= *at + OFFLINE_WAIT,
            None => false,
        }
    }

    pub fn lines(&self, now: Instant) -> Lines {
        if let Some((Finish::Offline { saved_patch }, at)) = &self.finished {
            let left = (*at + OFFLINE_WAIT).saturating_duration_since(now);
            let secs = left.as_secs_f32().ceil().max(1.0) as u32;
            return Lines {
                status: "Couldn't check for updates".into(),
                detail: format!("Using saved data {saved_patch}. Continuing in {secs} s."),
                bar: None,
                button: "Continue",
                quiet: false,
            };
        }
        match &self.progress {
            Progress::Checking => Lines {
                status: "Checking for updates…".into(),
                detail: match (&self.updated_to, &self.held_back) {
                    (Some(version), _) => format!("Updated to {version}."),
                    (None, Some(version)) => format!(
                        "{version} didn't start here last time, so Augur stays on v{}.",
                        env!("CARGO_PKG_VERSION")
                    ),
                    (None, None) => "Tier stats, augments and play styles.".into(),
                },
                bar: None,
                button: "Use saved data",
                quiet: true,
            },
            Progress::Step { what, n, m } => Lines {
                status: "Updating game data…".into(),
                detail: format!("Downloading {what}\u{a0}({n}\u{a0}of\u{a0}{m})."),
                bar: Some(*n as f32 / (*m).max(1) as f32),
                button: "Use saved data",
                quiet: true,
            },
        }
    }
}

/// Paint the startup window's content; true when its button was clicked.
pub fn draw(ui: &mut Ui, lines: &Lines) -> bool {
    let margin = vec2(28.0, 26.0);
    let width = STARTUP_WIDTH - 2.0 * margin.x;
    let mut clicked = false;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(margin.x as i8, margin.y as i8)).show(ui, |ui| {
        ui.set_width(width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 58.0), Sense::hover());
        brand::wordmark(ui.painter(), rect.min, 44.0);
        ui.add_space(16.0);
        let status = theme::lines(ui, &lines.status, fonts::strong(18.0), TEXT, width, 1);
        let (rect, _) = ui.allocate_exact_size(vec2(width, status.size().y), Sense::hover());
        ui.painter().galley(rect.min, status, TEXT);
        ui.add_space(5.0);
        let (detail, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let galley = theme::lines(ui, &lines.detail, fonts::ui(13.0), SUB, width, 2);
        ui.painter().galley(detail.min, galley, SUB);
        ui.add_space(14.0);
        let (track, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
        if let Some(fill) = lines.bar {
            ui.painter().rect_filled(track, 2.0, BUTTON);
            let mut done = track;
            done.set_width(track.width() * fill.clamp(0.0, 1.0));
            ui.painter().rect_filled(done, 2.0, INK);
        }
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(vec2(width, 30.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().button_padding = vec2(12.0, 4.0);
            let (ground, label) =
                if lines.quiet { (egui::Color32::TRANSPARENT, SUB) } else { (BUTTON, BUTTON_TEXT) };
            let text = RichText::new(lines.button).font(fonts::ui(13.0));
            let button = egui::Button::new(text).corner_radius(6.0).min_size(vec2(0.0, 30.0));
            clicked =
                ui.scope(|ui| crate::status::button_look(ui, ground, label).add(button)).inner.clicked();
        });
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    #[test]
    fn checking_then_a_step_then_done_after_the_minimum_time() {
        let t = t0();
        let mut s = Startup::new(t);
        assert_eq!(s.lines(t).status, "Checking for updates…");
        assert_eq!((s.lines(t).button, s.lines(t).quiet), ("Use saved data", true));
        s.progress(Progress::Step { what: "tier stats for patch 16.24".into(), n: 1, m: 2 });
        let l = s.lines(t);
        assert_eq!(l.status, "Updating game data…");
        assert_eq!(l.detail, "Downloading tier stats for patch 16.24\u{a0}(1\u{a0}of\u{a0}2).");
        assert_eq!(l.bar, Some(0.5));
        assert_eq!((l.button, l.quiet), ("Use saved data", true));
        s.finish(Finish::Done, t + Duration::from_millis(300));
        assert!(!s.done(t + Duration::from_millis(400)), "shown at least a second");
        assert!(s.done(t + MIN_SHOWN));
    }

    #[test]
    fn just_after_an_update_the_sub_line_says_so_and_the_window_stays_longer() {
        let t = t0();
        let mut s = Startup::new(t).updated_to(Some("v0.5.0".into()));
        let l = s.lines(t);
        assert_eq!((l.status.as_str(), l.detail.as_str()), ("Checking for updates…", "Updated to v0.5.0."));
        s.progress(Progress::Step { what: "play styles v7".into(), n: 1, m: 1 });
        assert_eq!(s.lines(t).detail, "Downloading play styles v7\u{a0}(1\u{a0}of\u{a0}1).");
        s.finish(Finish::Done, t);
        assert!(!s.done(t + MIN_SHOWN), "longer than usual");
        assert!(s.done(t + UPDATED_SHOWN));
        // Without an update, nothing changes.
        assert_eq!(Startup::new(t).updated_to(None), Startup::new(t));
    }

    #[test]
    fn a_held_back_update_is_said_while_checking_and_kept_up_to_be_read() {
        let t = t0();
        let mut s = Startup::new(t).held_back(Some("v9.9.9".into()));
        assert_eq!(
            s.lines(t).detail,
            format!("v9.9.9 didn't start here last time, so Augur stays on v{}.", env!("CARGO_PKG_VERSION"))
        );
        s.finish(Finish::Done, t);
        assert!(!s.done(t + MIN_SHOWN), "longer than usual");
        assert!(s.done(t + UPDATED_SHOWN));
        assert_eq!(Startup::new(t).held_back(None), Startup::new(t));
    }

    #[test]
    fn a_slow_update_closes_as_soon_as_it_ends() {
        let t = t0();
        let mut s = Startup::new(t);
        assert!(!s.done(t + Duration::from_secs(30)), "still working");
        s.finish(Finish::Done, t + Duration::from_secs(30));
        assert!(s.done(t + Duration::from_secs(30)));
    }

    #[test]
    fn offline_counts_down_then_continues() {
        let t = t0();
        let mut s = Startup::new(t);
        s.finish(Finish::Offline { saved_patch: "16.23".into() }, t);
        let l = s.lines(t);
        assert_eq!(l.status, "Couldn't check for updates");
        assert_eq!(l.detail, "Using saved data 16.23. Continuing in 3 s.");
        assert_eq!((l.button, l.quiet), ("Continue", false));
        assert_eq!(
            s.lines(t + Duration::from_millis(1500)).detail,
            "Using saved data 16.23. Continuing in 2 s."
        );
        assert!(!s.done(t + Duration::from_millis(2900)));
        assert!(s.done(t + OFFLINE_WAIT));
    }

    /// The fill colors of the shapes `draw` paints for `lines`.
    fn fills(lines: &Lines) -> Vec<egui::Color32> {
        fn walk(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(r) => out.push(r.fill),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw(ui, lines);
        });
        full.textures_delta.clear();
        let mut out = Vec::new();
        full.shapes.iter().for_each(|c| walk(&c.shape, &mut out));
        out
    }

    /// The button's label and ground as painted with the pointer at `pointer`, after the frames
    /// before it on `ctx`.
    fn painted_button(
        ctx: &egui::Context,
        lines: &Lines,
        pointer: Option<egui::Pos2>,
    ) -> Vec<(egui::Rect, egui::Color32)> {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(STARTUP_WIDTH, 300.0))),
            ..Default::default()
        };
        input.events.push(match pointer {
            Some(p) => egui::Event::PointerMoved(p),
            None => egui::Event::PointerGone,
        });
        let mut full = ctx.run_ui(input, |ui| {
            draw(ui, lines);
        });
        full.textures_delta.clear();
        full.shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == lines.button => {
                    Some((egui::Rect::from_min_size(t.pos, t.galley.size()), t.fallback_color))
                }
                egui::Shape::Rect(r) if r.rect.height() <= 30.5 && r.rect.height() > 20.0 => {
                    Some((r.rect, r.fill))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_button_stays_put_under_the_pointer_and_only_changes_colour() {
        for (button, quiet) in [("Use saved data", true), ("Continue", false)] {
            let lines = Lines { status: "Checking".into(), detail: String::new(), bar: None, button, quiet };
            let ctx = egui::Context::default();
            fonts::install(&ctx, fonts::UiFaces::default());
            painted_button(&ctx, &lines, None);
            let rest = painted_button(&ctx, &lines, None);
            assert!(!rest.is_empty(), "{button}");
            let label = rest.iter().map(|(r, _)| *r).reduce(|a, b| a.union(b)).unwrap();
            for _ in 0..2 {
                painted_button(&ctx, &lines, Some(label.center()));
            }
            let hovered = painted_button(&ctx, &lines, Some(label.center()));
            let places = |p: &[(egui::Rect, egui::Color32)]| p.iter().map(|(r, _)| *r).collect::<Vec<_>>();
            assert_eq!(places(&hovered), places(&rest), "{button}");
            assert_ne!(hovered, rest, "{button}: hovering changes a colour");
            // Pressed: nothing moves either.
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(STARTUP_WIDTH, 300.0))),
                ..Default::default()
            };
            input.events.push(egui::Event::PointerButton {
                pos: label.center(),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            let mut full = ctx.run_ui(input, |ui| {
                draw(ui, &lines);
            });
            full.textures_delta.clear();
            let pressed = painted_button(&ctx, &lines, Some(label.center()));
            assert_eq!(places(&pressed), places(&rest), "{button}: pressed");
        }
    }

    #[test]
    fn the_button_is_filled_by_its_style_not_its_label() {
        for button in ["Use saved data", "Continue"] {
            for quiet in [true, false] {
                let lines = Lines { status: String::new(), detail: String::new(), bar: None, button, quiet };
                assert_eq!(fills(&lines).contains(&BUTTON), !quiet, "{button:?}, quiet {quiet}");
            }
        }
    }

    #[test]
    fn every_heading_fits_one_row_at_the_window_width() {
        let t = t0();
        let mut checking = Startup::new(t);
        let mut offline = Startup::new(t);
        offline.finish(Finish::Offline { saved_patch: "16.23".into() }, t);
        let mut step = Startup::new(t);
        step.progress(Progress::Step { what: "the augment and champion lists".into(), n: 2, m: 3 });
        checking.progress(Progress::Checking);
        // Segoe UI is wider or narrower than egui's font, so keep 24 points spare.
        let width = STARTUP_WIDTH - 56.0 - 24.0;
        let ctx = egui::Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for s in [&checking, &step, &offline] {
                let status = s.lines(t).status;
                let galley = theme::lines(ui, &status, fonts::strong(18.0), TEXT, width, 1);
                assert!(!galley.elided && galley.rows.len() == 1, "{status:?} is {} wide", galley.size().x);
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn the_step_count_stays_in_one_piece() {
        let mut s = Startup::new(t0());
        s.progress(Progress::Step { what: "the augment and champion lists".into(), n: 2, m: 3 });
        assert_eq!(
            s.lines(t0()).detail,
            "Downloading the augment and champion lists\u{a0}(2\u{a0}of\u{a0}3)."
        );
    }

    #[test]
    fn the_button_skips_at_once() {
        let t = t0();
        let mut s = Startup::new(t);
        s.skip();
        assert!(s.done(t));
    }
}
