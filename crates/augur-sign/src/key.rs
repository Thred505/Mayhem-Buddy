//! Making keys, signing and verifying. Every signature covers a context string as well as the
//! message, so a signature made for one use never verifies for another.

use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};

/// A new key pair. `private` is PKCS#8 (what ring reads back); `public` is the raw 32-byte key.
pub struct KeyPair {
    /// The private key, as PKCS#8 bytes.
    pub private: Vec<u8>,
    /// The public key's 32 bytes.
    pub public: [u8; 32],
}

/// A new Ed25519 key pair.
pub fn generate() -> Result<KeyPair, String> {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| "couldn't make a key pair".to_string())?;
    let private = pkcs8.as_ref().to_vec();
    let public = public_key(&private)?;
    Ok(KeyPair { private, public })
}

/// The public half of a PKCS#8 private key.
pub fn public_key(private: &[u8]) -> Result<[u8; 32], String> {
    let pair = pair(private)?;
    pair.public_key().as_ref().try_into().map_err(|_| "the public key isn't 32 bytes".to_string())
}

/// Signs `message` for `context`. The context is part of what is signed, so a signature made
/// for one use never verifies for another.
pub fn sign(private: &[u8], context: &str, message: &[u8]) -> Result<[u8; 64], String> {
    let signature = pair(private)?.sign(&signed_bytes(context, message));
    signature.as_ref().try_into().map_err(|_| "the signature isn't 64 bytes".to_string())
}

/// Ok when one of `keys` signed `message` for `context`.
pub fn verify(keys: &[[u8; 32]], context: &str, message: &[u8], signature: &[u8]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("no public key is built in".into());
    }
    let signed = signed_bytes(context, message);
    let good =
        keys.iter().any(|key| UnparsedPublicKey::new(&ED25519, key).verify(&signed, signature).is_ok());
    if good { Ok(()) } else { Err("the signature isn't from a trusted key".into()) }
}

/// What is really signed: a fixed prefix, the context, then the message.
fn signed_bytes(context: &str, message: &[u8]) -> Vec<u8> {
    let mut bytes = b"augur-sign v1\0".to_vec();
    bytes.extend_from_slice(context.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(message);
    bytes
}

fn pair(private: &[u8]) -> Result<Ed25519KeyPair, String> {
    Ed25519KeyPair::from_pkcs8(private)
        .map_err(|e| format!("the private key isn't a valid Ed25519 key ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_verifies_with_its_key_and_context() {
        let pair = generate().unwrap();
        let sig = sign(&pair.private, "test", b"message").unwrap();
        assert_eq!(verify(&[pair.public], "test", b"message", &sig), Ok(()));
        // Any of the trusted keys will do.
        let other = generate().unwrap();
        assert_eq!(verify(&[other.public, pair.public], "test", b"message", &sig), Ok(()));
    }

    #[test]
    fn another_key_message_context_or_a_cut_signature_fails() {
        let pair = generate().unwrap();
        let other = generate().unwrap();
        let sig = sign(&pair.private, "test", b"message").unwrap();
        assert!(verify(&[other.public], "test", b"message", &sig).unwrap_err().contains("trusted key"));
        assert!(verify(&[pair.public], "test", b"messagE", &sig).is_err());
        assert!(verify(&[pair.public], "other", b"message", &sig).is_err());
        assert!(verify(&[pair.public], "test", b"message", &sig[..63]).is_err());
        let mut flipped = sig;
        flipped[10] ^= 1;
        assert!(verify(&[pair.public], "test", b"message", &flipped).is_err());
    }

    #[test]
    fn the_context_and_message_cant_trade_bytes() {
        // "ab" + "c" and "a" + "bc" are different signed bytes, thanks to the 0 between them.
        let pair = generate().unwrap();
        let sig = sign(&pair.private, "ab", b"c").unwrap();
        assert!(verify(&[pair.public], "a", b"bc", &sig).is_err());
    }

    #[test]
    fn no_keys_verifies_nothing() {
        let pair = generate().unwrap();
        let sig = sign(&pair.private, "test", b"message").unwrap();
        assert_eq!(verify(&[], "test", b"message", &sig), Err("no public key is built in".into()));
    }

    #[test]
    fn the_public_key_comes_back_from_the_private_one() {
        let pair = generate().unwrap();
        assert_eq!(public_key(&pair.private).unwrap(), pair.public);
        assert!(public_key(b"not a key").unwrap_err().contains("isn't a valid Ed25519 key"));
        assert!(sign(b"not a key", "test", b"m").is_err());
    }

    #[test]
    fn the_built_in_keys_dont_trust_a_new_key() {
        let pair = generate().unwrap();
        let sig = sign(&pair.private, "test", b"message").unwrap();
        assert!(verify(crate::KEYS, "test", b"message", &sig).is_err());
    }
}
