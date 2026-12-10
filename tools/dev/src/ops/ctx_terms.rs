//! Term normalisation shared by the ctx index and its queries.
//!
//! Identifiers split at `_`, `-`, `::`, case changes and digits; words are lowercased and lightly
//! stemmed (plural, -ing, -ed) the same way on both sides, so `WindowStates`, `window_state` and
//! "window states" meet on `window` + `state`.

use std::collections::BTreeMap;

const STOP: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "in", "into", "is", "it",
    "its", "of", "on", "or", "the", "to", "with", "without", "via", "use", "uses", "used", "using",
    "make", "makes", "add", "adds", "added", "fix", "fixes", "fixed", "keep", "keeps", "only",
    "no", "not", "when", "then", "than", "this", "that", "these", "those", "so", "do", "does",
    "after", "before", "over", "under", "per", "new", "old", "all", "any", "each", "one", "two",
    "now", "more", "less", "also", "just", "still", "own", "out", "up", "off", "same", "instead",
];
/// Short words that still carry meaning in this codebase.
const SHORT: &[&str] = &[
    "gl", "ui", "ip", "io", "id", "fd", "os", "wm", "ab", "dl", "vm", "hz", "px",
];

pub type Terms = BTreeMap<String, f32>;

fn stem(word: &str) -> String {
    let length = word.chars().count();

    if length > 4 && word.ends_with("ies") {
        return format!("{}y", &word[..word.len() - 3]);
    }

    if length > 5 && word.ends_with("ing") {
        return word[..word.len() - 3].to_string();
    }

    if length > 4 && word.ends_with("ed") && !word.ends_with("eed") {
        return word[..word.len() - 2].to_string();
    }

    if length > 3 && word.ends_with('s') && !["ss", "us", "is"].iter().any(|e| word.ends_with(e)) {
        return word[..word.len() - 1].to_string();
    }

    word.to_string()
}

/// Raw words of TEXT: `[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|[0-9]+`, lowercased. Only ASCII
/// matches, so scanning bytes skips every multi-byte character.
fn words(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let lower = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_lowercase);
    let run = |from: usize, test: fn(&u8) -> bool| {
        from + bytes[from..].iter().take_while(|b| test(b)).count()
    };

    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let c = bytes[at];

        let end = if c.is_ascii_uppercase() {
            let upper = run(at, u8::is_ascii_uppercase);

            if upper - at >= 2 && lower(upper) {
                upper - 1
            } else if upper - at == 1 && lower(upper) {
                run(upper, u8::is_ascii_lowercase)
            } else {
                upper
            }
        } else if c.is_ascii_lowercase() {
            run(at, u8::is_ascii_lowercase)
        } else if c.is_ascii_digit() {
            run(at, u8::is_ascii_digit)
        } else {
            at += 1;
            continue;
        };

        found.push(text[at..end].to_ascii_lowercase());
        at = end;
    }

    found
}

/// Every normalised sub-word of TEXT, in order, duplicates kept.
pub fn split(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|word| word.chars().count() > 2 || SHORT.contains(&word.as_str()))
        .map(|word| stem(&word))
        .collect()
}

/// Distinct query terms in order, stop words removed.
pub fn query_terms(text: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();

    for word in split(text) {
        if !STOP.contains(&word.as_str()) && !seen.contains(&word) {
            seen.push(word);
        }
    }

    seen
}

pub fn add(terms: &mut Terms, words: &[String], weight: f32) {
    for word in words {
        *terms.entry(word.clone()).or_insert(0.0) += weight;
    }
}

/// Estimated model tokens of TEXT (3.7 bytes per token).
pub fn tokens_of(text: &str) -> usize {
    #[expect(clippy::cast_precision_loss, reason = "text sizes are small")]
    let bytes = text.len() as f64;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rounded positive count"
    )]
    let tokens = (bytes / 3.7).round() as usize;

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_split_identifiers() {
        assert_eq!(
            query_terms("WindowStates: the window_state fix"),
            ["window", "state"]
        );
        assert_eq!(split("HTTPServer v2 ui"), ["http", "server", "ui"]);
    }
}
