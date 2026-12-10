//! Declaration-level readability rules: single-letter API names and unformatted macros.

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

pub fn macro_issues(masked_lines: &[&str]) -> Vec<Issue> {
    let declaration = re(r"\bmacro_rules!\s*\w+\s*([(\{\[])");
    let mut depth = 0i64;
    let mut issues = Vec::new();

    for (index, line) in masked_lines.iter().enumerate() {
        let content = line.trim_start();
        let opening = declaration
            .captures(content)
            .and_then(|c| c.get(1))
            .map(|m| m.start());

        if opening.is_none() && depth == 0 {
            continue;
        }

        let body = opening.map_or(content, |start| &content[start..]);

        depth += body.bytes().filter(|b| b"({[".contains(b)).count() as i64;
        depth -= body.bytes().filter(|b| b")}]".contains(b)).count() as i64;

        if (opening.is_some() && depth == 0) || body.contains("=>{") {
            issues.push(("unformatted-macro", index + 1));
        }
    }

    issues
}
