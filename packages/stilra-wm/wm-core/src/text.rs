//! Bounds for client-controlled strings the compositor forwards to other clients.

/// Longest title, app ID or class forwarded to clients. A Wayland event holds
/// 4096 bytes; a longer string kills the receiving client.
pub const MAX_CLIENT_TEXT: usize = 1024;

/// `text` cut at a character boundary to at most [`MAX_CLIENT_TEXT`] bytes.
pub fn clamp(text: &str) -> &str {
    &text[..text.floor_char_boundary(MAX_CLIENT_TEXT)]
}

/// `bytes` cut to at most [`MAX_CLIENT_TEXT`] bytes without splitting a UTF-8 sequence.
pub fn clamp_bytes(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len().min(MAX_CLIENT_TEXT);

    while end > 0 && end < bytes.len() && bytes[end] & 0xC0 == 0x80 {
        end -= 1;
    }

    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_at_character_boundaries() {
        let text = "é".repeat(MAX_CLIENT_TEXT);
        assert_eq!(clamp(&text).len(), MAX_CLIENT_TEXT);
        let text = format!("a{}", "é".repeat(MAX_CLIENT_TEXT));
        assert_eq!(clamp(&text).len(), MAX_CLIENT_TEXT - 1);
        assert!(std::str::from_utf8(clamp_bytes(text.as_bytes())).is_ok());
        assert_eq!(clamp("short"), "short");
    }
}
