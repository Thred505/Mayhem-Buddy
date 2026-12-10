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
// Used by the Windows overlay window; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod exclude;
// Used by the game loop's reader; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod ink;
// Used by the main window; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod main_window;
mod paths;
// Used by the Windows capture; on Linux its test only.
#[cfg_attr(not(windows), allow(dead_code))]
mod pixels;
// Used by the Windows overlay window; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod place;
// Used by the game loop; on Linux its tests only.
#[cfg_attr(not(windows), allow(dead_code))]
mod reader_log;
// `--watch` runs on Windows only, so on Linux its parts are used by tests alone.
#[cfg_attr(not(windows), allow(dead_code))]
mod report;
#[cfg_attr(not(windows), allow(dead_code))]
mod run;
#[cfg(windows)]
mod spells_window;
#[cfg_attr(not(windows), allow(dead_code))]
mod watch;
#[cfg(windows)]
mod win;

use augur_core::fetch::Http;
use augur_core::icons::Icons;
use augur_core::pack::DataPack;
use augur_core::reasons::{self, Reasons};
use augur_core::refresh::{self, Sources};
use augur_core::styles::{self, StylePack};
use augur_core::update::{self, Progress};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Built by `augur-data build`; compiled in so Augur always starts, even offline.
const STARTER: &str = include_str!("../../../data/starter.json");
/// The play-style list and its item icons, also from `augur-data build`.
const STYLES: &str = include_str!("../../../data/styles.json");
const ICONS: &[u8] = include_bytes!("../../../data/icons.bin");
/// The card reasons, also from `augur-data build`.
const REASONS: &str = include_str!("../../../data/reasons.json");

fn main() -> ExitCode {
    #[cfg(windows)]
    win::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The app runs once: a second start brings the first one's window forward and ends. Started
    // while the first one is still starting, it waits a little for that window.
    #[cfg(windows)]
    if args.is_empty() && !win::first_instance() {
        if let Some(window) = look_for(win::running_window, std::thread::sleep) {
            win::raise(window);
        }
        return ExitCode::SUCCESS;
    }
    #[cfg(windows)]
    if !args.is_empty() {
        win::attach_console();
        win::init_winrt();
    }
    #[cfg_attr(not(windows), allow(unused_variables))]
    let ((pack, list, reasons, icons), loaded) = load_data(&paths::data_dir());
    // Set by the app's game loop when it stops on an error or a panic, which it shows in its own
    // box before it closes the window.
    let loop_failed = Arc::new(AtomicBool::new(false));
    let result = match args.first().map(String::as_str) {
        #[cfg(windows)]
        None => app::run(pack, list, reasons, icons, loaded, &paths::logs_dir(), loop_failed.clone()),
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

/// What `find` finds first, for a second start looking for the first one's window: asked at once,
/// then again after each 100 ms `sleep`, for 3 s in all. The first one makes its window only once
/// it has loaded its data, and shows it after its first frame.
#[cfg_attr(not(windows), allow(dead_code))]
fn look_for<T>(mut find: impl FnMut() -> Option<T>, mut sleep: impl FnMut(Duration)) -> Option<T> {
    const EVERY: Duration = Duration::from_millis(100);
    const WAIT: Duration = Duration::from_secs(3);
    let mut slept = Duration::ZERO;
    loop {
        if let Some(found) = find() {
            return Some(found);
        }
        if slept >= WAIT {
            return None;
        }
        sleep(EVERY);
        slept += EVERY;
    }
}

/// "v0.5.0", this version, when the launcher has just updated the app: it says what it replaced in
/// `AUGUR_UPDATED_FROM`.
#[cfg_attr(not(windows), allow(dead_code))]
fn just_updated_to() -> Option<String> {
    updated_to(std::env::var_os(augur_sign::contract::UPDATED_FROM))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn updated_to(from: Option<std::ffi::OsString>) -> Option<String> {
    from.filter(|old| !old.is_empty()).map(|_| format!("v{}", env!("CARGO_PKG_VERSION")))
}

/// The data to start with, from `dir`'s cache or the built-in copies, and where each came from.
/// The built-in copies are temporaries here, so they are dropped once the data is loaded and don't
/// stay in memory for the whole session.
fn load_data(dir: &Path) -> ((DataPack, StylePack, Reasons, Icons), run::Loaded) {
    let starter = DataPack::from_json(STARTER).expect("the built-in data pack is valid");
    let (pack, pack_note) = refresh::load_noted(dir, &starter);
    let built_in = built_in_styles();
    let (list, list_note) = styles::load_noted(dir, &built_in);
    let built_in_r = built_in_reasons();
    let (reasons, reasons_note) = reasons::load_noted(dir, &built_in_r);
    let built_in_i = built_in_icons();
    let (icons, icons_note) = styles::load_icons_noted(dir, &built_in_i, list.version);
    let loaded = run::Loaded {
        pack: run::loaded_from(pack != starter, pack_note),
        styles: run::loaded_from(list != built_in, list_note),
        reasons: run::loaded_from(reasons != built_in_r, reasons_note),
        icons: run::loaded_from(icons != built_in_i, icons_note),
    };
    ((pack, list, reasons, icons), loaded)
}

fn built_in_styles() -> StylePack {
    StylePack::from_json(STYLES).expect("the built-in play-style list is valid").0
}

fn built_in_icons() -> Icons {
    Icons::decode(ICONS).expect("the built-in icons are valid")
}

fn built_in_reasons() -> Reasons {
    Reasons::from_json(REASONS).expect("the built-in card reasons are valid")
}

fn summary(current: DataPack, current_list: StylePack) {
    let data = paths::data_dir();
    let mut report = |p| match p {
        Progress::Checking => println!("Checking for new game data..."),
        Progress::Step { what, n, m } => println!("Downloading {what} ({n} of {m})."),
    };
    let reasons = reasons::load(&data, &built_in_reasons());
    let mut ready = None;
    let u = update::run(
        &Http::new(),
        &Sources::default(),
        &data,
        current,
        &current_list,
        &reasons,
        &mut report,
        &mut |p, o| ready = Some((p, o)),
    );
    let (pack, pack_outcome) = ready.expect("update::run always hands the pack over");
    println!(
        "Augur {}: data from patch {} (AramHex #{}), {} augments, {} champions. Refresh: {:?}",
        env!("CARGO_PKG_VERSION"),
        pack.patch,
        pack.aramhex_seq,
        pack.augments.len(),
        pack.champions.len(),
        pack_outcome
    );
    let r = u.styles;
    let icons = r.icons.unwrap_or_else(|| styles::load_icons(&data, &built_in_icons(), r.styles.version));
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
    fn a_second_start_looks_for_the_first_one_s_window_every_100_ms_for_3_s() {
        let (mut looks, mut slept) = (0, Vec::new());
        let found: Option<()> = look_for(
            || {
                looks += 1;
                None
            },
            |pause| slept.push(pause),
        );
        assert_eq!(found, None);
        // At once, then after each of 30 pauses of 100 ms: the last look is 3 s in.
        assert_eq!(looks, 31);
        assert!(slept.iter().all(|&pause| pause == Duration::from_millis(100)), "{slept:?}");
        assert_eq!(slept.iter().sum::<Duration>(), Duration::from_secs(3));
    }

    #[test]
    fn the_look_ends_as_soon_as_the_window_is_there() {
        // Already there: no wait at all.
        let mut slept = Vec::new();
        assert_eq!(look_for(|| Some("window"), |pause| slept.push(pause)), Some("window"));
        assert!(slept.is_empty());
        // There on the fourth look, 300 ms in.
        let mut looks = 0;
        let found = look_for(
            || {
                looks += 1;
                (looks == 4).then_some(looks)
            },
            |pause| slept.push(pause),
        );
        assert_eq!(found, Some(4));
        assert_eq!(slept.iter().sum::<Duration>(), Duration::from_millis(300));
    }

    #[test]
    fn the_launcher_s_note_turns_into_updated_to_this_version() {
        let this = format!("v{}", env!("CARGO_PKG_VERSION"));
        assert_eq!(updated_to(Some("0.4.1".into())), Some(this));
        assert_eq!(updated_to(Some("".into())), None);
        assert_eq!(updated_to(None), None);
    }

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

    #[test]
    fn a_refused_styles_cache_is_said_and_the_built_in_list_used() {
        let dir = std::env::temp_dir().join(format!("augur-loaded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(styles::STYLES_FILE), "not json").unwrap();
        let (_, loaded) = load_data(&dir);
        assert!(loaded.styles.starts_with("built in (cached styles.json refused"), "{loaded:?}");
        assert_eq!((loaded.pack.as_str(), loaded.reasons.as_str()), ("built in", "built in"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_built_in_card_reasons_load() {
        assert!(built_in_reasons().version > 0);
    }
}
