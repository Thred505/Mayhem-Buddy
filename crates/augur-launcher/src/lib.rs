#![warn(missing_docs)]
//! The launcher: `augur.exe`, the file people download once. At each start it checks GitHub for a
//! newer signed app, installs it in place, runs it, and goes back to the old one if the new one
//! won't start. Everything but the Windows glue (in `main.rs`) is here, so `cargo test` runs it on
//! Linux.

pub mod bug;
pub mod check;
pub mod flow;
pub mod install;
pub mod layout;
pub mod log;
pub mod net;
pub mod splash;
pub mod status;
#[cfg(test)]
pub(crate) mod testkit;
