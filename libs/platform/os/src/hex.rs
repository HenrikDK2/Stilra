//! Lowercase hex text.

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Two lowercase hex digits per byte.
pub(crate) fn lower(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);

    for &byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 15)]));
    }

    text
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    #[test]
    fn matches_format_spec() {
        let all: Vec<u8> = (0..=255).collect();
        let expected: String = all.iter().fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        });
        assert_eq!(super::lower(&all), expected);
        assert_eq!(super::lower(&[]), "");
    }
}
