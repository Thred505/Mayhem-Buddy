//! The app: one native window on the main thread, showing the startup view and then the main view
//! (`augur_ui::shell`). The startup update and the game-following loop run on their own threads
//! and publish into `Shared`.

use crate::paths;
use augur_core::fetch::Http;
use augur_core::game::Status;
use augur_core::pack::DataPack;
use augur_core::refresh::Sources;
use augur_core::styles::StylePack;
use augur_core::update;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::shell::{Shared, Shell};
use augur_ui::startup::{Finish, Startup};
use augur_ui::status::{Action, View, data_line};
use augur_ui::theme;
use eframe::egui::{self, SystemTheme, ViewportCommand};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

/// The Grade logo, drawn by `augur_ui::brand::app_icon` and rendered by `augur-preview`.
const ICON: &[u8] = include_bytes!("../assets/icon-256.png");

pub fn run(pack: DataPack, styles: StylePack, logs: &Path) -> Result<(), String> {
    let view = View {
        status: Status::WaitingForLeague,
        champion: None,
        data: data_line(&pack.patch, Some(styles.version)),
    };
    let shared = Arc::new(Mutex::new(Shared { startup: Startup::new(Instant::now()), view }));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Augur")
        .with_inner_size([theme::STARTUP_WIDTH, 250.0])
        .with_decorations(false)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_drag_and_drop(false)
        // Every window shares the GL config made for this one, so it's asked for see-through, for
        // the overlay. This window stays opaque: it paints its whole body.
        .with_transparent(true);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let logs = logs.to_path_buf();
    // Lines for augur.log from the window's own code, which has no log; the game loop says them.
    let (_window_log, said) = mpsc::channel::<String>();
    eframe::run_native(
        "Augur",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            // The minimum shown time counts from here, not from before the window existed.
            Shared::lock(&shared).startup = Startup::new(Instant::now());
            fonts::install(&ctx, UiFaces::segoe(&windows_fonts()));
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
            start_workers(&ctx, &shared, pack, styles, &logs, said);
            Ok(Box::new(App { shell: Shell::new(shared), logs }))
        }),
    )
    .map_err(|e| format!("Augur couldn't open its window: {e}"))
}

struct App {
    shell: Shell,
    logs: PathBuf,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The clear is see-through, for the overlay, so this window paints its own body. Past its
        // edges, so the fill's anti-aliased fringe falls outside the window.
        ui.painter().rect_filled(ui.ctx().viewport_rect().expand(2.0), 0.0, theme::BG);
        let frame = self.shell.frame(ui, Instant::now());
        for c in frame.commands {
            ui.ctx().send_viewport_cmd(c);
        }
        match frame.action {
            Action::OpenLogs => {
                let _ = std::process::Command::new("explorer").arg(&self.logs).spawn();
            }
            Action::Quit => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            Action::None => {}
        }
        if let Some(after) = frame.repaint_after {
            ui.ctx().request_repaint_after(after);
        }
    }

    /// Every window's clear: see-through, for the overlay.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// The update, then the game loop it hands its result to. Each asks the window to redraw when
/// it publishes. The game loop also says the lines on `said`.
fn start_workers(
    ctx: &egui::Context,
    shared: &Arc<Mutex<Shared>>,
    pack: DataPack,
    styles: StylePack,
    logs: &Path,
    said: mpsc::Receiver<String>,
) {
    let (tx, updated) = mpsc::channel();
    {
        let (ctx, shared, pack) = (ctx.clone(), shared.clone(), pack.clone());
        let styles = styles.clone();
        std::thread::spawn(move || {
            let saved_patch = pack.patch.clone();
            let ran = std::panic::catch_unwind(AssertUnwindSafe(|| {
                let mut report = |progress| {
                    Shared::lock(&shared).startup.progress(progress);
                    ctx.request_repaint();
                };
                update::run(&Http::new(), &Sources::default(), &paths::data_dir(), pack, &styles, &mut report)
            }));
            match ran {
                Ok(u) => {
                    let finish = if u.offline { Finish::Offline { saved_patch } } else { Finish::Done };
                    Shared::lock(&shared).startup.finish(finish, Instant::now());
                    ctx.request_repaint();
                    let _ = tx.send(u);
                }
                // The window moves on as if offline; the game loop keeps the data it has.
                Err(_) => {
                    Shared::lock(&shared).startup.finish(Finish::Offline { saved_patch }, Instant::now());
                    ctx.request_repaint();
                }
            }
        });
    }
    let (ctx, shared, logs) = (ctx.clone(), shared.clone(), logs.to_path_buf());
    std::thread::spawn(move || {
        let publish = |view: &View| {
            Shared::lock(&shared).view = view.clone();
            ctx.request_repaint();
        };
        let ran = std::panic::catch_unwind(AssertUnwindSafe(|| {
            crate::run::run(pack, styles, &logs, updated, said, publish)
        }));
        let failure = match ran {
            Ok(Ok(())) => None,
            Ok(Err(e)) => Some(e),
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|m| m.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown error".to_string());
                Some(format!("Augur stopped following League: {message}"))
            }
        };
        if let Some(e) = failure {
            crate::win::error_box(&e);
            ctx.send_viewport_cmd(ViewportCommand::Close);
            ctx.request_repaint();
        }
    });
}

fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

fn windows_fonts() -> PathBuf {
    std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts")
}
