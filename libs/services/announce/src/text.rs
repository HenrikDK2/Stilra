//! Names as devices announce them are untrusted text. Only names safe to
//! show and store pass, so a hostile one falls through to the next source.

/// Where an announced name came from, best first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Via {
    #[default]
    /// DNS-SD instance such as `_device-info._tcp` or `_smb._tcp`.
    Service,
    NetBios,
    Mdns,
    Llmnr,
}

/// Longest name kept. Machine names are 15 to 63 characters; a nickname is
/// a label, not a sentence.
pub const MAX_CHARS: usize = 48;

/// Control, bidi, zero-width and tag characters: never shown in a name.
pub fn invisible(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{ad}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// Text safe to show and store: trimmed, no control, bidi or zero-width
/// characters, at most [`MAX_CHARS`]. `None` for empty or hostile input, so a
/// bad name falls through to the next source instead of showing garbage.
pub fn clean(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() || text.chars().any(invisible) || text.chars().count() > MAX_CHARS {
        return None;
    }
    Some(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_trims_and_bounds_without_altering_inner_text() {
        assert_eq!(clean("  Ann's Mac  ").as_deref(), Some("Ann's Mac"));
        assert_eq!(clean("Büro-PC 2").as_deref(), Some("Büro-PC 2"));
        assert_eq!(
            clean(&"é".repeat(MAX_CHARS)).map(|t| t.chars().count()),
            Some(MAX_CHARS)
        );
        assert_eq!(clean(&"é".repeat(MAX_CHARS + 1)), None);
        for bad in [
            "\n",
            "a\rb",
            "\u{85}",
            "\u{feff}x",
            "a\u{2066}b",
            "a\u{ad}b",
            "\u{e0041}",
        ] {
            assert_eq!(clean(bad), None, "{bad:?}");
        }
    }
}
