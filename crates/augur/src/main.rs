//! Augur, the ARAM: Mayhem augment overlay for Windows.
//!
//!   augur                  follow League: read the cards at each pick and track the picks
//!                          (elsewhere than Windows: the same as --data)
//!   augur --data           load the built-in data, refresh it once, print a summary
//!   augur --check [folder] is OCR ready, is League open, and read the screenshots in folder
//!   augur --watch          read the cards whenever they're up in a real game, and log what it read
//!
//! The overlay arrives in build step 4.

mod check;
mod paths;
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
use augur_core::pack::DataPack;
use augur_core::refresh::{self, Sources};
use std::path::Path;
use std::process::ExitCode;

/// Built by `augur-data build`; compiled in so Augur always starts, even offline.
const STARTER: &str = include_str!("../../../data/starter.json");
const CREDIT: &str = "Augment stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0";

fn main() -> ExitCode {
    #[cfg(windows)]
    win::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let starter = DataPack::from_json(STARTER).expect("the built-in data pack is valid");
    let pack = refresh::load(&paths::data_dir(), &starter);
    let result = match args.first().map(String::as_str) {
        #[cfg(windows)]
        None => run::run(pack, &paths::logs_dir()),
        #[cfg(not(windows))]
        None => {
            summary(pack);
            Ok(())
        }
        Some("--data") => {
            summary(pack);
            Ok(())
        }
        Some("--check") => check::run(args.get(1).map(Path::new), &pack),
        Some("--watch") => watch::run(&pack, &paths::logs_dir()),
        Some(_) => Err("usage: augur [--data | --check [folder] | --watch]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn summary(current: DataPack) {
    let (pack, outcome) = refresh::refresh(&Http::new(), &Sources::default(), &paths::data_dir(), current);
    println!(
        "Augur {}: data from patch {} (AramHex #{}), {} augments, {} champions. Refresh: {:?}",
        env!("CARGO_PKG_VERSION"),
        pack.patch,
        pack.aramhex_seq,
        pack.augments.len(),
        pack.champions.len(),
        outcome
    );
    println!("{CREDIT}");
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
}
