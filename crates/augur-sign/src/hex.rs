//! Lowercase hex, for keys and signatures as text.

/// Lowercase hex of `bytes`.
pub fn encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The bytes of `text`, which may have whitespace around it (a key pasted with a line break).
pub fn decode(text: &str) -> Result<Vec<u8>, String> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return Err("hex text has an odd number of digits".into());
    }
    // Two hex digits a byte, checked one by one: a number parser would also take a sign.
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| match (digit(pair[0]), digit(pair[1])) {
            (Some(high), Some(low)) => Ok(high * 16 + low),
            _ => Err("hex text has a character that isn't a hex digit".to_string()),
        })
        .collect()
}

/// The value of one ASCII hex digit, capitals included.
fn digit(c: u8) -> Option<u8> {
    char::from(c).to_digit(16).map(|d| d as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_go_to_lowercase_hex_and_back() {
        let bytes = [0x00, 0x0f, 0xa0, 0xff];
        assert_eq!(encode(&bytes), "000fa0ff");
        assert_eq!(decode("000fa0ff").unwrap(), bytes);
        assert_eq!(decode("000FA0FF").unwrap(), bytes, "capitals are read too");
        assert_eq!(decode("  000fa0ff\n").unwrap(), bytes, "whitespace around it is dropped");
        assert_eq!(decode("").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn odd_lengths_and_other_characters_are_refused() {
        assert!(decode("abc").unwrap_err().contains("odd"));
        assert!(decode("zz").unwrap_err().contains("hex digit"));
        assert!(decode("0 0").is_err());
        assert!(decode("é0").is_err(), "a two-byte character never splits into a digit pair");
    }

    #[test]
    fn a_digit_pair_with_a_sign_is_refused() {
        // Rust's number parser takes a leading "+", so "+f" once read as 0x0f.
        for text in ["+f", "00+a", "+0+0", "-1"] {
            assert!(decode(text).unwrap_err().contains("hex digit"), "{text}");
        }
    }
}
