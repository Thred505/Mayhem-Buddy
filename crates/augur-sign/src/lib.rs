#![warn(missing_docs)]
//! Signing for Augur's releases: the release job signs a small manifest of the app, and the launcher
//! checks that signature before it installs anything. Ed25519 through ring; keys and signatures are
//! lowercase hex text.

pub mod contract;
pub mod hex;
pub mod key;
pub mod manifest;
pub mod version;

pub use manifest::Manifest;
pub use version::Version;

/// The public keys whose signatures the launcher and `augur-sign verify` accept. A list, so a later
/// launcher can trust an old and a new key while a key is replaced. The release key's private half
/// lives only in the GitHub secret the release job signs with.
pub const KEYS: &[[u8; 32]] = &[key("8421ef2db47d6f134aff79eff64486e3fd717d733ecff50cb3740e85cc5cd2f2")];

/// A public key from its hex, read when Augur is compiled, so a typo stops the build.
const fn key(hex: &str) -> [u8; 32] {
    let digits = hex.as_bytes();
    assert!(digits.len() == 64, "a public key is 64 hex digits");
    let mut key = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        key[i] = digit(digits[2 * i]) * 16 + digit(digits[2 * i + 1]);
        i += 1;
    }
    key
}

const fn digit(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("a public key is lowercase hex"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_key_is_the_one_trusted_key() {
        assert_eq!(KEYS.len(), 1);
        assert_eq!(hex::encode(&KEYS[0]), "8421ef2db47d6f134aff79eff64486e3fd717d733ecff50cb3740e85cc5cd2f2");
    }

    #[test]
    fn a_key_reads_from_its_hex() {
        let mut expected = [0u8; 32];
        expected[0] = 0x0f;
        expected[31] = 0xa0;
        assert_eq!(key(&format!("0f{}a0", "00".repeat(30))), expected);
    }
}
