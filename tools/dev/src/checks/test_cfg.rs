//! Evaluate whether a Rust configuration excludes production builds.

use crate::common::rustlex::{Kind, Token, lex};

mod item;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    No,
    Yes,
    Unknown,
}

/// Only exclude code when the predicate is false with production's test flags disabled.
pub(crate) fn only_for_tests(attribute: &[&str]) -> bool {
    let attribute = attribute
        .strip_prefix(&["#", "["])
        .or_else(|| attribute.strip_prefix(&["#", "!", "["]));
    let Some(["cfg", "(", predicate @ .., ")", "]"]) = attribute else {
        return false;
    };
    evaluate(predicate) == Value::No
}

fn evaluate(predicate: &[&str]) -> Value {
    match predicate {
        ["test"] | ["feature", "=", "\"unit-tests\""] => Value::No,
        ["not", "(", operand @ .., ")"] => match evaluate(operand) {
            Value::No => Value::Yes,
            Value::Yes => Value::No,
            Value::Unknown => Value::Unknown,
        },
        [operator @ ("all" | "any"), "(", operands @ .., ")"] => {
            let all = *operator == "all";
            let decisive = if all { Value::No } else { Value::Yes };
            let mut answer = if all { Value::Yes } else { Value::No };
            for operand in split(operands) {
                let value = evaluate(operand);
                if value == decisive {
                    return decisive;
                }
                if value == Value::Unknown {
                    answer = value;
                }
            }
            answer
        }
        _ => Value::Unknown,
    }
}

fn split<'a>(tokens: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> {
    let (mut depth, mut start) = (0usize, 0usize);
    (0..=tokens.len()).filter_map(move |index| match tokens.get(index) {
        Some(&"(") => {
            depth += 1;
            None
        }
        Some(&")") => {
            depth = depth.saturating_sub(1);
            None
        }
        None | Some(&",") if depth == 0 => {
            let operand = &tokens[start..index];
            start = index + 1;
            (!operand.is_empty()).then_some(operand)
        }
        _ => None,
    })
}

/// A test attribute's path ends in `test`. Arguments follow the path.
pub(crate) fn is_test_attribute(tokens: &[Token]) -> bool {
    let mut last = "";
    for token in tokens {
        match token.value.as_str() {
            "(" => break,
            "=" | "," => return false,
            word => last = word,
        }
    }
    last == "test"
}

/// Blank the test item and its attributes while preserving the original source offsets.
pub(super) fn without_test_items(source: &str, code: String) -> String {
    if !source.contains("cfg") && !source.contains("test") {
        return code;
    }

    let tokens: Vec<_> = lex(source)
        .into_iter()
        .filter(|token| !matches!(token.kind, Kind::Doc | Kind::Cmt))
        .collect();
    let mut code = code.into_bytes();
    let value = |index: usize| tokens.get(index).map_or("", |token| token.value.as_str());
    let mut scopes = item::Scopes::default();
    let mut at = 0;
    while at < tokens.len() {
        let first = at;
        let mut test = false;
        while value(at) == "#" && value(at + 1) == "[" {
            let Some(end) = item::group_end(&tokens, at + 1) else {
                break;
            };

            let words: Vec<_> = tokens[at..end]
                .iter()
                .map(|token| token.value.as_str())
                .collect();
            test |= only_for_tests(&words) || is_test_attribute(&tokens[at + 2..end - 1]);
            at = end;
        }

        if test && let Some(end) = item::item_end(&tokens, at, scopes.in_fields()) {
            let token = &tokens[end - 1];
            for byte in &mut code[tokens[first].offset..token.offset + token.value.len()] {
                if *byte != b'\n' {
                    *byte = b' ';
                }
            }

            at = end;
        } else if at == first {
            scopes.step(&tokens, at);
            at += 1;
        }
    }
    String::from_utf8(code).expect("blanking complete tokens preserves UTF-8")
}

#[cfg(test)]
mod tests;
