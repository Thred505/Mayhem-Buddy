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
    (0..text.len())
        .step_by(2)
        .map(|i| {
            text.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| "hex text has a character that isn't a hex digit".to_string())
        })
        .collect()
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
}
