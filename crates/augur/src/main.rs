//! Augur, the ARAM: Mayhem augment overlay for Windows.
//! Build step 1: load the built-in data pack, refresh it once, and say what it has.
//! The overlay, card reader and game watcher arrive in later steps.

use augur_core::fetch::Http;
use augur_core::pack::DataPack;
use augur_core::refresh::{self, Sources};
use std::path::PathBuf;

/// Built by `augur-data build`; compiled in so Augur always starts, even offline.
const STARTER: &str = include_str!("../../../data/starter.json");

/// `%LOCALAPPDATA%\Augur\data` on Windows; `~/.cache/augur/data` when testing on Linux.
fn data_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(dir) => PathBuf::from(dir).join("Augur").join("data"),
        None => {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            home.join(".cache").join("augur").join("data")
        }
    }
}

fn main() {
    let starter = DataPack::from_json(STARTER).expect("the built-in data pack is valid");
    let dir = data_dir();
    let current = refresh::load(&dir, &starter);
    let (pack, outcome) = refresh::refresh(&Http::new(), &Sources::default(), &dir, current);
    println!(
        "Augur {}: data from patch {} (AramHex #{}), {} augments, {} champions. Refresh: {:?}",
        env!("CARGO_PKG_VERSION"),
        pack.patch,
        pack.aramhex_seq,
        pack.augments.len(),
        pack.champions.len(),
        outcome
    );
    println!("Augment stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0");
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
