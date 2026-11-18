//! Augur, the ARAM: Mayhem augment overlay for Windows.
//! Load the built-in data, refresh it once, print a summary. `--check` and `--watch` arrive in the
//! next task; the overlay and game watcher in later build steps.

mod paths;
// `--watch` (next task) uses these, and it runs on Windows only.
#[cfg_attr(not(windows), allow(dead_code))]
mod report;

use augur_core::fetch::Http;
use augur_core::pack::DataPack;
use augur_core::refresh::{self, Sources};
use std::process::ExitCode;

/// Built by `augur-data build`; compiled in so Augur always starts, even offline.
const STARTER: &str = include_str!("../../../data/starter.json");
const CREDIT: &str = "Augment stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let starter = DataPack::from_json(STARTER).expect("the built-in data pack is valid");
    let pack = refresh::load(&paths::data_dir(), &starter);
    let result: Result<(), String> = match args.first().map(String::as_str) {
        None => {
            summary(pack);
            Ok(())
        }
        Some(_) => Err("usage: augur".into()),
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
