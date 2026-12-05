//! Augur, the ARAM: Mayhem augment overlay for Windows.
//!
//!   augur                  the app: check for new data, then follow League in its window
//!                          (elsewhere than Windows: the same as --data)
//!   augur --data           load the built-in data, refresh it once, print a summary
//!   augur --check [folder] is OCR ready, is League open, and read the screenshots in folder
//!   augur --watch          read the cards whenever they're up in a real game, and log what it read
//!
//! The exe has no console; the three flags print to the terminal they're started from.

// No console window for a double-click run; `win::attach_console` serves the flags.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
mod check;
mod paths;
// Used by the Windows capture; on Linux its test only.
#[cfg_attr(not(windows), allow(dead_code))]
mod pixels;
// Used by the Windows overlay window; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod place;
// `--watch` runs on Windows only, so on Linux its parts are used by tests alone.
#[cfg_attr(not(windows), allow(dead_code))]
mod report;
#[cfg_attr(not(windows), allow(dead_code))]
mod run;
#[cfg_attr(not(windows), allow(dead_code))]
mod watch;
#[cfg(windows)]
mod win;

use augur_core::fetch::Http;
use augur_core::icons::Icons;
use augur_core::pack::DataPack;
use augur_core::refresh::{self, Sources};
use augur_core::styles::{self, StylePack};
use augur_core::update::{self, Progress};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Built by `augur-data build`; compiled in so Augur always starts, even offline.
const STARTER: &str = include_str!("../../../data/starter.json");
/// The play-style list and its item icons, also from `augur-data build`.
const STYLES: &str = include_str!("../../../data/styles.json");
const ICONS: &[u8] = include_bytes!("../../../data/icons.bin");

fn main() -> ExitCode {
    #[cfg(windows)]
    win::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The app runs once: a second start brings the first one's window forward and ends.
    #[cfg(windows)]
    if args.is_empty() && !win::first_instance() {
        win::raise_running();
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    if !args.is_empty() {
        win::attach_console();
        win::init_winrt();
    }
    let starter = DataPack::from_json(STARTER).expect("the built-in data pack is valid");
    let pack = refresh::load(&paths::data_dir(), &starter);
    let list = styles::load(&paths::data_dir(), &built_in_styles());
    // Set by the app's game loop when it stops on an error or a panic, which it shows in its own
    // box before it closes the window.
    let loop_failed = Arc::new(AtomicBool::new(false));
    let result = match args.first().map(String::as_str) {
        #[cfg(windows)]
        None => app::run(
            pack,
            list,
            styles::load_icons(&paths::data_dir(), &built_in_icons()),
            &paths::logs_dir(),
            loop_failed.clone(),
        ),
        #[cfg(not(windows))]
        None => {
            summary(pack, list);
            Ok(())
        }
        Some("--data") => {
            summary(pack, list);
            Ok(())
        }
        Some("--check") => check::run(args.get(1).map(Path::new), &pack),
        Some("--watch") => watch::run(&pack, &paths::logs_dir()),
        Some(_) => Err("usage: augur [--data | --check [folder] | --watch]".into()),
    };
    match result {
        Ok(()) if loop_failed.load(Ordering::SeqCst) => ExitCode::FAILURE,
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            // A double-click run has no terminal to read that in.
            #[cfg(windows)]
            if args.is_empty() {
                win::error_box(&e);
            }
            ExitCode::FAILURE
        }
    }
}

fn built_in_styles() -> StylePack {
    StylePack::from_json(STYLES).expect("the built-in play-style list is valid").0
}

fn built_in_icons() -> Icons {
    Icons::decode(ICONS).expect("the built-in icons are valid")
}

fn summary(current: DataPack, current_list: StylePack) {
    let data = paths::data_dir();
    let mut report = |p| match p {
        Progress::Checking => println!("Checking for new game data..."),
        Progress::Step { what, n, m } => println!("Downloading {what} ({n} of {m})."),
    };
    let u = update::run(&Http::new(), &Sources::default(), &data, current, &current_list, &mut report);
    let pack = u.pack;
    println!(
        "Augur {}: data from patch {} (AramHex #{}), {} augments, {} champions. Refresh: {:?}",
        env!("CARGO_PKG_VERSION"),
        pack.patch,
        pack.aramhex_seq,
        pack.augments.len(),
        pack.champions.len(),
        u.pack_outcome
    );
    let r = u.styles;
    let icons = r.icons.unwrap_or_else(|| styles::load_icons(&data, &built_in_icons()));
    let mut list = r.styles;
    let mut warnings = r.warnings;
    warnings.extend(list.retain_known(&pack));
    let targets: usize = list.styles.iter().map(|s| s.targets.len()).sum();
    println!(
        "Play styles: v{} (patch {}), {} styles, {targets} champion targets, {} item icons. Refresh: {:?}",
        list.version,
        list.patch,
        list.styles.len(),
        icons.png.len(),
        r.outcome
    );
    for w in warnings {
        println!("  {w}");
    }
    for line in augur_core::credits::CREDITS {
        println!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_pack_loads_and_covers_mayhem() {
        let pack = DataPack::from_json(STARTER).unwrap();
        assert!(pack.augments.len() >= 200, "{} augments", pack.augments.len());
        assert!(pack.champions.len() >= 150, "{} champions", pack.champions.len());
        assert!(pack.tiers.len() >= 150, "{} champions with tiers", pack.tiers.len());
    }

    #[test]
    fn the_built_in_play_styles_load_with_an_icon_for_every_item() {
        let (list, warnings) = StylePack::from_json(STYLES).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let icons = built_in_icons();
        assert_eq!(icons.version, list.version);
        assert!(list.items.keys().all(|id| icons.png.contains_key(id)), "an item without an icon");
        let mut fitted = list.clone();
        let trimmed = fitted.retain_known(&DataPack::from_json(STARTER).unwrap());
        assert!(trimmed.is_empty(), "{trimmed:?}");
    }
}
