//! Augur's shared logic: the data pack, tiers, scoring and the startup refresh.
//! Nothing here calls Windows, so `cargo test` runs on Linux.

pub mod aramhex;
pub mod cdragon;
pub mod fetch;
pub mod pack;
#[cfg(test)]
pub(crate) mod testkit;
pub mod tiers;
