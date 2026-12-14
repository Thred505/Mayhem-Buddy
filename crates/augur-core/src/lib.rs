//! Augur's shared logic: the data pack, tiers, scoring and the startup update.
//! Nothing here calls Windows, so `cargo test` runs on Linux.

pub mod aramhex;
pub mod band;
pub mod bench;
pub mod builds;
pub mod cache;
pub mod cdragon;
pub mod champion_rates;
pub mod combo;
pub mod credits;
pub mod fetch;
pub mod game;
pub mod geometry;
pub mod goals;
// Tests only: per-thread allocation counts for the soaks.
#[cfg(test)]
mod heap;
pub mod icons;
pub mod live_fields;
pub mod lobby;
pub mod localapi;
pub mod matcher;
pub mod notes;
pub mod overlay;
pub mod pack;
pub mod picks;
pub mod presence;
pub mod reader;
pub mod reasons;
pub mod refresh;
pub mod riot;
pub mod score;
pub mod settings;
pub mod spell_pairs;
pub mod start;
pub mod styles;
#[cfg(test)]
pub(crate) mod testkit;
pub mod tiers;
pub mod update;
