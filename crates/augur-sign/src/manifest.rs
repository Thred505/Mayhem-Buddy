//! The release manifest: what the release job signs and the launcher checks before it downloads the
//! app. Signing the manifest rather than the exe signs the version too, so an old release can't be
//! passed off as new.

use crate::Version;
use crate::hex;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};

/// The context every manifest signature is made for.
pub const CONTEXT: &str = "augur-app manifest";
/// The manifest layout this code reads and writes. A launcher refuses any other.
pub const FORMAT: u32 = 1;
/// The one file a manifest may name.
pub const APP_NAME: &str = crate::contract::APP_EXE;
/// Apps above this size are refused (the app is about 11 MB).
pub const MAX_SIZE: u64 = 64 * 1024 * 1024;

/// The release manifest, as signed. Fields this code doesn't know are ignored, not refused: the
/// whole file is signed, so refusing them adds no security, and it would make any field added later
/// a break for every launcher already shipped. An incompatible change bumps `format` instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The manifest layout; see `FORMAT`.
    pub format: u32,
    /// The app's file name; always `APP_NAME`.
    pub name: String,
    /// The release's version.
    pub version: Version,
    /// The app's size in bytes.
    pub size: u64,
    /// Lowercase hex.
    pub sha256: String,
}

impl Manifest {
    /// The manifest for this app build.
    pub fn for_app(exe: &[u8], version: Version) -> Manifest {
        Manifest {
            format: FORMAT,
            name: APP_NAME.into(),
            version,
            size: exe.len() as u64,
            sha256: hex::encode(digest(&SHA256, exe).as_ref()),
        }
    }

    /// The manifest as the JSON that is signed.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a manifest always serializes")
    }

    /// A manifest from its file. Only this format, this file name, a sane size
    /// and a well-formed hash are accepted.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }
        let head: Head =
            serde_json::from_slice(bytes).map_err(|e| format!("the manifest isn't valid: {e}"))?;
        if head.format != FORMAT {
            return Err(format!(
                "the manifest is format {}, and this launcher reads format {FORMAT}",
                head.format
            ));
        }
        let m: Manifest =
            serde_json::from_slice(bytes).map_err(|e| format!("the manifest isn't valid: {e}"))?;
        if m.name != APP_NAME {
            return Err(format!("the manifest names {:?}, not {APP_NAME}", m.name));
        }
        if m.size == 0 || m.size > MAX_SIZE {
            return Err(format!("the manifest's size {} is out of range", m.size));
        }
        let hash_ok =
            m.sha256.len() == 64 && m.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hash_ok {
            return Err("the manifest's sha256 isn't 64 lowercase hex digits".into());
        }
        Ok(m)
    }

    /// Whether a file of `size` bytes with this SHA-256 is the one the manifest names.
    pub fn matches(&self, size: u64, sha256: &[u8]) -> bool {
        size == self.size && hex::encode(sha256) == self.sha256
    }
}

/// The text of `augur-app.json.sig` for `signature`: lowercase hex and a line break. The release job
/// writes it, and the launcher reads it back with `hex::decode`.
pub fn signature_text(signature: &[u8]) -> String {
    format!("{}\n", hex::encode(signature))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        Manifest::for_app(b"an app", Version::parse("0.5.0").unwrap())
    }

    #[test]
    fn a_manifest_names_the_app_its_version_size_and_hash() {
        let m = sample();
        assert_eq!(
            m.to_json(),
            format!(
                r#"{{"format":1,"name":"augur-app.exe","version":"0.5.0","size":6,"sha256":"{}"}}"#,
                m.sha256
            )
        );
        assert_eq!(Manifest::parse(m.to_json().as_bytes()).unwrap(), m);
        assert!(m.matches(6, digest(&SHA256, b"an app").as_ref()));
        assert!(!m.matches(6, digest(&SHA256, b"an apq").as_ref()));
        assert!(!m.matches(7, digest(&SHA256, b"an app").as_ref()));
    }

    #[test]
    fn another_format_is_refused_by_name() {
        let json = sample().to_json().replace(r#""format":1"#, r#""format":2"#);
        assert!(Manifest::parse(json.as_bytes()).unwrap_err().contains("format 2"));
        // Even when format 2 has fields format 1 doesn't know.
        let json = r#"{"format":2,"delta":"x"}"#;
        assert!(Manifest::parse(json.as_bytes()).unwrap_err().contains("format 2"));
    }

    #[test]
    fn a_field_this_code_doesn_t_know_is_ignored() {
        let json = sample().to_json().replace(r#""format":1,"#, r#""format":1,"note":"x","#);
        assert!(json.contains("note"));
        assert_eq!(Manifest::parse(json.as_bytes()).unwrap(), sample());
    }

    #[test]
    fn a_wrong_name_size_hash_or_version_is_refused() {
        let good = sample().to_json();
        let hash = sample().sha256;
        for (from, to) in [
            ("augur-app.exe", "evil.exe"),
            (r#""size":6"#, r#""size":0"#),
            (r#""size":6"#, r#""size":67108865"#),
            (hash.as_str(), "abc"),
            (hash.as_str(), &hash.to_uppercase()),
            (r#""version":"0.5.0""#, r#""version":"0.5""#),
        ] {
            let json = good.replace(from, to);
            assert_ne!(json, good);
            assert!(Manifest::parse(json.as_bytes()).is_err(), "{json}");
        }
        assert!(Manifest::parse(b"not json").is_err());
    }
}
