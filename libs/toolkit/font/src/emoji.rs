//! Keep emoji sequences together for fallback, shaping and line fitting.

const JOINER: char = '\u{200d}';
const KEYCAP: char = '\u{20e3}';

/// A cheap screen before loading the color face. Its cmap decides actual coverage.
pub fn emoji_candidate(ch: char) -> bool {
    matches!(ch, '\u{1f000}'..='\u{1faff}' | '\u{2190}'..='\u{2bff}' | '\u{fe0f}'
        | KEYCAP | '‼' | '⁉' | '〰' | '〽' | '㊗' | '㊙')
}

fn regional(ch: char) -> bool {
    matches!(ch, '🇦'..='🇿')
}

/// Length in bytes of the first scalar, including any emoji presentation
/// selector, keycap, skin tone, regional pair, tag or joined pictographs.
pub(super) fn unit_len(text: &str, first: char) -> usize {
    let mut end = first.len_utf8();
    let mut rest = text[end..].chars().peekable();
    if regional(first) && rest.peek().is_some_and(|&ch| regional(ch)) {
        return end + 4;
    }

    let mut pictograph = emoji_candidate(first);
    // Bound the work for malformed labels containing thousands of selectors.
    while end < 96
        && let Some(&next) = rest.peek()
    {
        match next {
            '\u{fe0e}' | '\u{fe0f}' | KEYCAP => {}
            '🏻'..='🏿' | '\u{e0020}'..='\u{e007f}' if pictograph => {}
            JOINER if pictograph => {
                rest.next();
                let Some(&joined) = rest.peek().filter(|&&ch| emoji_candidate(ch)) else {
                    break;
                };
                end += JOINER.len_utf8() + joined.len_utf8();
                rest.next();
                continue;
            }
            _ => break,
        }
        end += next.len_utf8();
        pictograph |= next == '\u{fe0f}';
        rest.next();
    }
    end
}

/// Byte offsets and slices of individual characters or whole emoji sequences.
pub fn text_units(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at;
        let first = text[start..].chars().next()?;
        at += unit_len(&text[start..], first);
        Some((start, &text[start..at]))
    })
}
