//! Renders Augur's windows and its app icon to PNG without a display, on Linux. egui lays out and
//! tessellates exactly as it does in the app, and a small software rasterizer fills the triangles.
//! Use it to check the windows against the design mocks.
//!
//!   cargo run -p augur-preview -- <out dir>

mod raster;

use egui::Color32;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.first().map(String::as_str).unwrap_or("preview"));
    std::fs::create_dir_all(&out).expect("create the output folder");
    let no_faces = || augur_ui::fonts::UiFaces { regular: None, semibold: None };
    for px in [256u32, 48, 32, 16] {
        let img = raster::render_window(100.0, px as f32 / 100.0, Color32::TRANSPARENT, no_faces(), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(100.0, 100.0), egui::Sense::hover());
            augur_ui::brand::app_icon(ui.painter(), rect);
        });
        img.save(out.join(format!("icon-{px}.png"))).expect("save the PNG");
    }
    println!("wrote 4 icon sizes to {}", out.display());
}
