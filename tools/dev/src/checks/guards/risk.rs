//! Every journey case names its risk: the `Meta` literal in a case file has a `risk:` of at
//! least four words, the failure the case exists to catch.

use super::rust_sources;
use crate::common::Result;
use crate::common::rx::re;

const MIN_WORDS: usize = 4;

/// The balanced `{ ... }` body that starts at `open` (the index of `{`).
fn body(text: &str, open: usize) -> &str {
    let mut depth = 0usize;

    for (offset, byte) in text.bytes().enumerate().skip(open) {
        depth += usize::from(byte == b'{');
        depth = depth.saturating_sub(usize::from(byte == b'}'));

        if depth == 0 {
            return &text[open..=offset];
        }
    }

    &text[open..]
}

/// The first string literal of `text`, unescaped enough to count words.
fn literal(text: &str) -> Option<String> {
    let start = text.trim_start().strip_prefix('"')?;
    let mut value = String::new();
    let mut chars = start.chars();

    while let Some(character) = chars.next() {
        match character {
            '"' => return Some(value),
            '\\' => {
                chars.next();
                value.push(' ');
            }
            other => value.push(other),
        }
    }

    None
}

fn problem(literal_body: &str) -> Option<&'static str> {
    let risk = re(r"\brisk\s*:\s*");
    let found = risk.find(literal_body)?;
    let rest = &literal_body[found.end()..];

    if ["concat!", "$"]
        .iter()
        .any(|prefix| rest.trim_start().starts_with(prefix))
    {
        return None;
    }

    match literal(rest) {
        Some(text) if text.split_whitespace().count() >= MIN_WORDS => None,
        _ => Some("risk must be a sentence naming the failure the case catches"),
    }
}

/// A journey source: `tests/journey_*.rs`, or such a file inside a grouped test binary
/// (`tests/<group>/journey_*.rs`).
fn is_journey_file(name: &str) -> bool {
    name.split_once("/tests/").is_some_and(|(_, rest)| {
        rest.rsplit('/')
            .next()
            .is_some_and(|file| file.starts_with("journey_"))
    })
}

/// Case files that build their `Meta` in a local `meta!(CONST, "name", "risk")` macro.
fn macro_problems() -> Result<Vec<String>> {
    let call = re(r#"\bmeta!\(\s*\w+\s*,\s*"[^"]*"\s*,\s*("(?:[^"\\]|\\.)*")"#);
    let mut problems = Vec::new();

    for (name, text) in rust_sources(&["packages", "libs"])? {
        if !is_journey_file(name) {
            continue;
        }

        for found in call.captures_iter(text) {
            let risk = literal(&found[1]).unwrap_or_default();

            if risk.split_whitespace().count() < MIN_WORDS {
                let start = found.get(0).map_or(0, |whole| whole.start());
                let line = text[..start].matches('\n').count() + 1;

                problems.push(format!(
                    "{name}:{line}: meta! risk is too short to name a failure"
                ));
            }
        }
    }

    Ok(problems)
}

pub fn check() -> Result<Vec<String>> {
    let meta = re(r"\bMeta\s*\{");
    let mut problems = Vec::new();
    let mut cases = 0;

    for (name, text) in rust_sources(&["packages", "libs"])? {
        if !is_journey_file(name) {
            continue;
        }

        for found in meta.find_iter(text) {
            let literal_body = body(text, found.end() - 1);
            let line = text[..found.start()].matches('\n').count() + 1;
            cases += 1;

            if re(r"(?m)^\s*\.\.\w").is_match(literal_body) {
                continue;
            } else if !re(r"\brisk\s*:").is_match(literal_body) {
                problems.push(format!("{name}:{line}: journey case has no risk"));
            } else if let Some(message) = problem(literal_body) {
                problems.push(format!("{name}:{line}: {message}"));
            }
        }
    }

    problems.extend(macro_problems()?);

    if problems.is_empty() {
        println!("journey risk ok ({cases} cases name their risk)");
    }

    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::problem;

    #[test]
    fn risk_must_be_a_sentence_and_may_be_a_macro_argument() {
        assert!(problem("{ risk: \"\", doc: 1 }").is_some());
        assert!(problem("{ risk: \"too short\" }").is_some());
        assert!(problem("{ risk: \"seek opens off its place after a drag\" }").is_none());
        assert!(problem("{ risk: $risk, doc: 1 }").is_none());
    }
}
