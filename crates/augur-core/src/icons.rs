//! Item icons, bundled in one small binary file (`data/icons.bin`) that ships next to the play-style
//! list. Riot's Data Dragon art, scaled down at build time.
//!
//! Layout, little-endian: `AUGI`, version (u64), count (u32), then per icon: item id (i64),
//! length (u32), PNG bytes.

use std::collections::BTreeMap;

const MAGIC: &[u8; 4] = b"AUGI";
const PNG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
/// One icon is a few KB; anything this big is not an icon.
pub const MAX_ICON: usize = 64 * 1024;
pub const MAX_ICONS: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icons {
    /// The play-style list version these icons were built with.
    pub version: u64,
    /// Item id -> PNG bytes.
    pub png: BTreeMap<i64, Vec<u8>>,
}

impl Icons {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(self.png.len() as u32).to_le_bytes());
        for (id, bytes) in &self.png {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        out
    }

    /// Every icon must be a PNG of at most `MAX_ICON` bytes. Anything else rejects the whole file.
    pub fn decode(bytes: &[u8]) -> Result<Icons, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != MAGIC {
            return Err("icons: not an Augur icon file".into());
        }
        let version = u64::from_le_bytes(r.take(8)?.try_into().expect("8 bytes"));
        let count = u32::from_le_bytes(r.take(4)?.try_into().expect("4 bytes")) as usize;
        if count > MAX_ICONS {
            return Err(format!("icons: {count} icons is too many"));
        }
        let mut png = BTreeMap::new();
        for _ in 0..count {
            let id = i64::from_le_bytes(r.take(8)?.try_into().expect("8 bytes"));
            let len = u32::from_le_bytes(r.take(4)?.try_into().expect("4 bytes")) as usize;
            if len > MAX_ICON {
                return Err(format!("icons: item {id}'s icon is {len} bytes"));
            }
            let data = r.take(len)?;
            if !data.starts_with(PNG) {
                return Err(format!("icons: item {id}'s icon is not a PNG"));
            }
            png.insert(id, data.to_vec());
        }
        if r.at != bytes.len() {
            return Err("icons: extra bytes after the last icon".into());
        }
        Ok(Icons { version, png })
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end =
            self.at.checked_add(n).filter(|&e| e <= self.bytes.len()).ok_or("icons: file is cut short")?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }
}

#[cfg(test)]
pub(crate) fn sample_icons(version: u64) -> Icons {
    let png = |tail: u8| [PNG.as_slice(), &[tail; 4]].concat();
    Icons { version, png: BTreeMap::from([(3118, png(1)), (4629, png(2))]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let icons = sample_icons(7);
        assert_eq!(Icons::decode(&icons.encode()).unwrap(), icons);
        assert_eq!(Icons::decode(&Icons::default().encode()).unwrap(), Icons::default());
    }

    #[test]
    fn rejects_other_files() {
        assert!(Icons::decode(b"{\"json\": 1}").unwrap_err().contains("not an Augur icon file"));
        assert!(Icons::decode(b"AU").unwrap_err().contains("cut short"));
    }

    #[test]
    fn rejects_cut_short_and_trailing_bytes() {
        let bytes = sample_icons(1).encode();
        assert!(Icons::decode(&bytes[..bytes.len() - 1]).unwrap_err().contains("cut short"));
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(Icons::decode(&longer).unwrap_err().contains("extra bytes"));
    }

    #[test]
    fn rejects_non_png_and_oversized_icons() {
        let mut icons = sample_icons(1);
        icons.png.insert(1, b"GIF89a".to_vec());
        assert!(Icons::decode(&icons.encode()).unwrap_err().contains("item 1's icon is not a PNG"));
        let mut big = sample_icons(1);
        big.png.insert(2, [PNG.as_slice(), &vec![0; MAX_ICON]].concat());
        assert!(Icons::decode(&big.encode()).unwrap_err().contains("item 2's icon is"));
    }

    #[test]
    fn rejects_absurd_counts_before_reading_them() {
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&1u64.to_le_bytes());
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(Icons::decode(&bytes).unwrap_err().contains("too many"));
    }
}
