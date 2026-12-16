//! Renders Augur's windows and its overlay to PNG without a display, on Linux. egui lays out and
//! tessellates exactly as it does in the app, and a small software rasterizer fills the triangles.
//! Use it to check the windows and the overlay against the design mocks.
//!
//!   cargo run -p augur-preview -- <out dir> [<fonts dir with segoeui.ttf and seguisb.ttf>]
//!
//! Without Segoe UI (Linux), DejaVu Sans stands in for it.

mod pick_scenes;
mod raster;
mod scenes;
mod stand_in;

use augur_core::game::Status;
use augur_ui::fonts::UiFaces;
use augur_ui::startup::{Finish, Progress, Startup};
use augur_ui::{startup, status, theme};
use egui::Color32;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The first of `name` under the DejaVu folders of Fedora and of Debian/Ubuntu that reads.
fn dejavu(name: &str) -> Option<Vec<u8>> {
    ["/usr/share/fonts/dejavu", "/usr/share/fonts/truetype/dejavu"]
        .iter()
        .find_map(|dir| std::fs::read(Path::new(dir).join(name)).ok())
}

fn faces(dir: Option<&Path>) -> UiFaces {
    match dir {
        Some(d) => UiFaces::segoe(d),
        None => UiFaces {
            regular: dejavu("DejaVuSans.ttf"),
            semibold: dejavu("DejaVuSans-Bold.ttf"),
            semibold_italic: dejavu("DejaVuSans-BoldOblique.ttf"),
        },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.first().map(String::as_str).unwrap_or("preview"));
    let fonts_dir = args.get(1).map(PathBuf::from);
    std::fs::create_dir_all(&out).expect("create the output folder");
    let scale = 2.0;
    let t = Instant::now();

    let mut checking = Startup::new(t);
    let mut updating = Startup::new(t);
    updating.progress(Progress::Step { what: "tier stats for patch 16.24".into(), n: 1, m: 2 });
    let mut offline = Startup::new(t);
    offline.finish(Finish::Offline { saved_patch: "16.23".into() }, t);
    checking.progress(Progress::Checking);
    let held_back = Startup::new(t).held_back(Some("v9.9.9".into()));
    let startups = [
        ("startup-checking", &checking),
        ("startup-updating", &updating),
        ("startup-offline", &offline),
        ("startup-held-back", &held_back),
    ];
    for (name, s) in startups {
        let lines = s.lines(t + Duration::from_millis(10));
        let img = raster::render_window(
            theme::STARTUP_WIDTH,
            scale,
            theme::BG,
            faces(fonts_dir.as_deref()),
            |ui| {
                startup::draw(ui, &lines);
            },
        );
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }

    let data = status::data_line("16.23", Some(248));
    // The last with card reading off: the notice and the Borderless reason that goes with it.
    let mains = [
        ("main-waiting", Status::WaitingForLeague, false),
        ("main-league-open", Status::LeagueOpen, false),
        ("main-in-game", Status::InGame, false),
        ("main-borderless", Status::SetBorderless, false),
        ("main-reading-off", Status::SetBorderless, true),
    ];
    let windows = startups.len() + mains.len() + 2;
    for (name, st, reading_off) in mains {
        let view = status::View {
            status: st,
            champion: Some("Senna".into()),
            data: data.clone(),
            logs_on: true,
            cleared: 0,
            reading_off,
        };
        let img =
            raster::render_window(theme::MAIN_WIDTH, scale, theme::BG, faces(fonts_dir.as_deref()), |ui| {
                status::draw(ui, &view, status::Row::Buttons);
            });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    // The bottom row asking before it clears the logs, and just after.
    let rows = [("main-asking", status::Row::Asking), ("main-cleared", status::Row::Cleared)];
    for (name, row) in rows {
        let view = status::View {
            status: Status::InGame,
            champion: Some("Senna".into()),
            data: data.clone(),
            logs_on: true,
            cleared: 0,
            reading_off: false,
        };
        let img =
            raster::render_window(theme::MAIN_WIDTH, scale, theme::BG, faces(fonts_dir.as_deref()), |ui| {
                status::draw(ui, &view, row);
            });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    for px in [256u32, 48, 32, 16] {
        let img = raster::render_window(100.0, px as f32 / 100.0, Color32::TRANSPARENT, faces(None), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(100.0, 100.0), egui::Sense::hover());
            augur_ui::brand::app_icon(ui.painter(), rect);
        });
        img.save(out.join(format!("icon-{px}.png"))).expect("save the PNG");
    }
    let shown = scenes::overlays(&out, || faces(fonts_dir.as_deref()))
        + scenes::combos(&out, || faces(fonts_dir.as_deref()))
        + scenes::paths(&out, || faces(fonts_dir.as_deref()))
        + scenes::stars(&out, || faces(fonts_dir.as_deref()))
        + scenes::bench_rates(&out, || faces(fonts_dir.as_deref()))
        + pick_scenes::picks(&out, || faces(fonts_dir.as_deref()));
    let lobbies = scenes::lobby(&out, scale, || faces(fonts_dir.as_deref()));
    println!(
        "wrote {} previews, {shown} overlay previews and 4 icon sizes to {}",
        windows + lobbies,
        out.display()
    );
}
