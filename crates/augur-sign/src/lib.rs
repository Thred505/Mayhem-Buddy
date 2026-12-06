//! Signing for Augur's releases: the release job signs a small manifest of the app, and the launcher
//! checks that signature before it installs anything. Ed25519 through ring; keys and signatures are
//! lowercase hex text.

pub mod hex;
pub mod key;
pub mod manifest;
pub mod version;

pub use manifest::Manifest;
pub use version::Version;

/// The public keys whose signatures the launcher and `augur-sign verify` accept. A list, so a later
/// launcher can trust an old and a new key while a key is replaced. Empty until the release key is
/// made: then nothing verifies, so nothing is installed and no release is published.
pub const KEYS: &[[u8; 32]] = &[];
