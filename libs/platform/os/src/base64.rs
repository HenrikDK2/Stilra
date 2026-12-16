//! Standard base64 with padding (RFC 4648), as GLib and PEM write it.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, byte)| {
            word | u32::from(*byte) << (16 - 8 * index)
        });

        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(
                    ALPHABET[(word >> (18 - 6 * index) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }

    out
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().as_bytes();

    if !text.len().is_multiple_of(4) {
        return None;
    }

    let mut out = Vec::with_capacity(text.len() / 4 * 3);

    for (index, chunk) in text.chunks(4).enumerate() {
        let last = (index + 1) * 4 == text.len();
        let padding = chunk.iter().rev().take_while(|byte| **byte == b'=').count();

        if padding > 2 || (padding > 0 && !last) {
            return None;
        }

        let mut word = 0u32;

        for byte in &chunk[..4 - padding] {
            let value = ALPHABET.iter().position(|candidate| candidate == byte)?;
            word = word << 6 | value as u32;
        }

        word <<= 6 * padding;
        out.extend(&word.to_be_bytes()[1..4 - padding]);
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_rejects_bad_padding() {
        for length in 0..8 {
            let data: Vec<u8> = (0..length).map(|byte| byte * 37).collect();

            assert_eq!(decode(&encode(&data)).unwrap(), data);
        }

        assert_eq!(encode(b"Man"), "TWFu");
        assert_eq!(encode(b"Ma"), "TWE=");
        assert!(decode("TW=u").is_none());
        assert!(decode("TWE=TWE=").is_none());
        assert!(decode("TWE").is_none());
    }
}
