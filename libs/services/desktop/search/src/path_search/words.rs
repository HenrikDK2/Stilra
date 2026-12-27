//! Word-boundary, CamelCase and bounded acronym matching over folded and original names.

use std::ops::ControlFlow;

use super::Normalization;

const MAX_ACRONYM_WORDS: usize = 16;
const MAX_ACRONYM_QUERY_CHARS: usize = 12;
const MAX_ACRONYM_CANDIDATE_BYTES: usize = 128;

/// Visit byte offsets in `folded` where words begin: start of string, after non-alphanumeric
/// separators, digit-to-letter transitions, and CamelCase boundaries when `original` is given.
pub(crate) fn for_each_word_start(
    folded: &str,
    original: Option<&str>,
    normalization: Normalization,
    mut visit: impl FnMut(usize) -> ControlFlow<()>,
) {
    if let Some(orig) = original
        && orig.is_ascii()
        && folded.is_ascii()
        && orig.len() == folded.len()
    {
        visit_ascii_starts(orig.as_bytes(), &mut visit);
        return;
    }

    if let Some(orig) = original
        && orig.chars().any(char::is_uppercase)
    {
        visit_unicode_starts(folded, orig, normalization, &mut visit);
        return;
    }

    visit_folded_starts(folded, &mut visit);
}

fn visit_ascii_starts(bytes: &[u8], visit: &mut impl FnMut(usize) -> ControlFlow<()>) {
    for (index, &byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_alphanumeric() {
            continue;
        }

        let is_start = if index == 0 {
            true
        } else {
            let prev = bytes[index - 1];
            !prev.is_ascii_alphanumeric()
                || (prev.is_ascii_lowercase() && byte.is_ascii_uppercase())
                || (prev.is_ascii_uppercase()
                    && byte.is_ascii_uppercase()
                    && bytes.get(index + 1).is_some_and(u8::is_ascii_lowercase))
                || (prev.is_ascii_digit() && byte.is_ascii_alphabetic())
        };

        if is_start && visit(index).is_break() {
            return;
        }
    }
}

fn visit_unicode_starts(
    folded: &str,
    orig: &str,
    normalization: Normalization,
    visit: &mut impl FnMut(usize) -> ControlFlow<()>,
) {
    let mut chars = orig.chars().peekable();
    let mut prev: Option<char> = None;
    let mut folded_pos = 0_usize;
    let mut buf = [0_u8; 4];

    while let Some(ch) = chars.next() {
        let folded_len = if ch.is_ascii() {
            1
        } else {
            normalization.apply(ch.encode_utf8(&mut buf)).len()
        };

        if folded_len == 0 {
            continue;
        }

        let next = chars.peek().copied();
        if ch.is_alphanumeric()
            && is_unicode_start(prev, ch, next)
            && folded_pos < folded.len()
            && folded.is_char_boundary(folded_pos)
            && visit(folded_pos).is_break()
        {
            return;
        }

        prev = Some(ch);
        folded_pos += folded_len;
    }
}

fn is_unicode_start(prev: Option<char>, ch: char, next: Option<char>) -> bool {
    let Some(prev) = prev else {
        return true;
    };

    !prev.is_alphanumeric()
        || (prev.is_lowercase() && ch.is_uppercase())
        || (prev.is_uppercase() && ch.is_uppercase() && next.is_some_and(char::is_lowercase))
        || (prev.is_numeric() && ch.is_alphabetic())
}

fn visit_folded_starts(folded: &str, visit: &mut impl FnMut(usize) -> ControlFlow<()>) {
    let mut prev: Option<char> = None;
    for (index, ch) in folded.char_indices() {
        let is_start = ch.is_alphanumeric()
            && prev.is_none_or(|p| !p.is_alphanumeric() || (p.is_numeric() && ch.is_alphabetic()));

        if is_start && visit(index).is_break() {
            return;
        }

        prev = Some(ch);
    }
}

/// Whether `token` matches as a prefix starting at any word or CamelCase boundary in `folded`.
pub(crate) fn matches_at_word_start(
    folded: &str,
    original: Option<&str>,
    normalization: Normalization,
    token: &str,
) -> bool {
    let mut matched = false;
    for_each_word_start(folded, original, normalization, |index| {
        if folded[index..].starts_with(token) {
            matched = true;
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    matched
}

/// Bounded ordered word-initial / CamelCase-initial match for alphanumeric queries of 2..=12 chars.
pub(crate) fn matches_acronym(
    query: &str,
    folded: &str,
    original: Option<&str>,
    normalization: Normalization,
) -> bool {
    let query_chars = query.chars().count();
    if !(2..=MAX_ACRONYM_QUERY_CHARS).contains(&query_chars)
        || folded.len() > MAX_ACRONYM_CANDIDATE_BYTES
        || !query.chars().all(char::is_alphanumeric)
    {
        return false;
    }

    let mut wanted = query.chars();
    let mut next_want = wanted.next();
    let mut words_seen = 0_usize;
    let mut matched = false;

    for_each_word_start(folded, original, normalization, |index| {
        words_seen += 1;
        if words_seen > MAX_ACRONYM_WORDS {
            return ControlFlow::Break(());
        }

        if folded[index..].chars().next() == next_want {
            next_want = wanted.next();
            if next_want.is_none() {
                matched = true;
                return ControlFlow::Break(());
            }
        }

        ControlFlow::Continue(())
    });
    matched
}
