//! Declaration-level readability rules: API and test names.

use super::quality::Issue;
use crate::common::rx::re;

const ALLOWED_NAMES: &str = "xyzwhijn";

pub fn api_names(masked: &str) -> Vec<Issue> {
    let item = re(r"\b(?:fn\s+\w+(?:\s*<[^;{}]*?>)?\s*\(|struct\s+\w+[^;{(]*\{)");
    let name = re(r"(?:^|,)\s*(?:pub(?:\([^)]*\))?\s+|mut\s+)?([a-zA-Z])\s*:");
    let mut issues = Vec::new();

    for found in item.find_iter(masked) {
        let opening = masked.as_bytes()[found.end() - 1];
        let closing = if opening == b'(' { b')' } else { b'}' };
        let mut depth = 1usize;
        let mut end = found.end();

        while end < masked.len() && depth > 0 {
            let byte = masked.as_bytes()[end];

            if byte == opening {
                depth += 1;
            } else if byte == closing {
                depth -= 1;
            }

            end += 1;
        }

        let parameters = &masked[found.end()..end];

        for hit in name.captures_iter(parameters) {
            let Some(letter) = hit.get(1) else { continue };
            let after = parameters[hit.get(0).map_or(0, |m| m.end())..]
                .chars()
                .next();

            if after == Some(':') || ALLOWED_NAMES.contains(letter.as_str()) {
                continue;
            }

            let line = masked[..found.end() + letter.start()].matches('\n').count() + 1;

            issues.push(("single-letter-api", line));
        }
    }

    issues
}

/// Words that name nothing: a test called only this states no behaviour.
const STUB_WORDS: &[&str] = &[
    "test", "tests", "works", "work", "basic", "smoke", "simple", "case", "sanity", "it", "ok",
];

/// `#[test]` functions whose name is a single word or only stub words and digits.
pub fn test_names(masked: &str) -> Vec<Issue> {
    if !masked.contains("#[test]") {
        return Vec::new();
    }

    let test = re(r"#\[test\]\s*(?:#\[[^\]]*\]\s*)*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)");
    let mut issues = Vec::new();

    for found in test.captures_iter(masked) {
        let words: Vec<&str> = found[1]
            .split('_')
            .filter(|word| !word.is_empty())
            .collect();
        let meaningful = words
            .iter()
            .filter(|word| !STUB_WORDS.contains(word) && !word.bytes().all(|b| b.is_ascii_digit()))
            .count();

        if words.len() < 2 || meaningful == 0 {
            let start = found.get(1).map_or(0, |name| name.start());

            issues.push(("vague-test-name", masked[..start].matches('\n').count() + 1));
        }
    }

    issues
}
