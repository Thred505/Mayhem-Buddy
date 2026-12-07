//! Release versions: `major.minor.patch`, compared as numbers.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// A release version, `major.minor.patch`, ordered the way releases are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// The first number.
    pub major: u32,
    /// The second number.
    pub minor: u32,
    /// The third number.
    pub patch: u32,
}

impl Version {
    /// Older than any release: an app that came without its manifest.
    pub const ZERO: Version = Version { major: 0, minor: 0, patch: 0 };

    /// "0.5.0": three numbers and nothing else (no "v", no "-beta", no leading zeros).
    pub fn parse(text: &str) -> Result<Version, String> {
        let bad = || format!("{text:?} isn't a version like 0.5.0");
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit());
            let leading_zero = part.len() > 1 && part.starts_with('0');
            if digits && !leading_zero { part.parse::<u32>().ok() } else { None }
        });
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) => {
                Ok(Version { major, minor, patch })
            }
            _ => Err(bad()),
        }
    }

    /// A release tag, "v0.5.0".
    pub fn from_tag(tag: &str) -> Result<Version, String> {
        tag.strip_prefix('v')
            .ok_or_else(|| format!("{tag:?} isn't a tag like v0.5.0"))
            .and_then(Version::parse)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Version, D::Error> {
        let text = String::deserialize(d)?;
        Version::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_read_and_print_as_three_numbers() {
        assert_eq!(v("0.5.0"), Version { major: 0, minor: 5, patch: 0 });
        assert_eq!(v("12.0.103").to_string(), "12.0.103");
        assert_eq!(Version::from_tag("v0.5.1").unwrap(), v("0.5.1"));
    }

    #[test]
    fn they_compare_as_numbers_not_text() {
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.5.1") > v("0.5.0"));
        assert!(Version::ZERO < v("0.0.1"));
    }

    #[test]
    fn anything_else_is_refused() {
        for bad in [
            "",
            "0.5",
            "0.5.0.1",
            "v0.5.0",
            "0.5.0-beta",
            "0.5.x",
            "00.5.0",
            "0..5",
            " 0.5.0",
            "1234567890.0.0",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad:?}");
        }
        assert!(Version::from_tag("0.5.0").is_err(), "a tag starts with v");
    }

    #[test]
    fn json_holds_the_version_as_a_string() {
        assert_eq!(serde_json::to_string(&v("0.5.0")).unwrap(), "\"0.5.0\"");
        assert_eq!(serde_json::from_str::<Version>("\"0.5.0\"").unwrap(), v("0.5.0"));
        assert!(serde_json::from_str::<Version>("\"0.5\"").is_err());
    }
}
