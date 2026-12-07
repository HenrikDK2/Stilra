/// A word with one substitution, dropped/extra character, or swapped neighbors.
/// Short queries and non-ASCII text use the caller's literal matching.
pub(super) fn matches(text: &str, query: &str) -> bool {
    if query.len() < 4 || !query.is_ascii() {
        return false;
    }

    text.split(|character: char| !character.is_alphanumeric())
        .any(|word| {
            let word = word.as_bytes();
            [query.len(), query.len() - 1, query.len() + 1]
                .into_iter()
                .filter_map(|length| word.get(..length))
                .any(|prefix| prefix.is_ascii() && one_edit(prefix, query.as_bytes()))
        })
}

fn one_edit(mut left: &[u8], mut right: &[u8]) -> bool {
    while let ([a, left_tail @ ..], [b, right_tail @ ..]) = (left, right) {
        if a != b {
            break;
        }

        left = left_tail;
        right = right_tail;
    }

    match (left, right) {
        ([_, tail @ ..], other) if tail.len() == other.len() => tail == other,
        (other, [_, tail @ ..]) if tail.len() == other.len() => tail == other,
        ([_, a @ ..], [_, b @ ..]) if a == b => true,
        ([a, b, tail @ ..], [c, d, rest @ ..]) => a == d && b == c && tail == rest,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn typo_in_a_word() {
        for query in ["friefox", "firefoxx", "irefox", "firefx", "firefix"] {
            assert!(matches("mozilla firefox", query), "{query}");
        }

        assert!(!matches("firefox", "friefxo"));
        assert!(!matches("cat", "cta"));
        assert!(!matches("årstider", "arstider"));
    }
}
