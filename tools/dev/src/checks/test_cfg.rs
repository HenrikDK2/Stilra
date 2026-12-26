//! Evaluate whether a Rust configuration excludes production builds.

use crate::common::rustlex::{Kind, Token, lex};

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

fn closing(tokens: &[Token], at: usize, open: &str, close: &str) -> Option<usize> {
    let mut depth = 1;
    for (index, token) in tokens.iter().enumerate().skip(at + 1) {
        depth += usize::from(token.value == open);
        depth -= usize::from(token.value == close);
        if depth == 0 {
            return Some(index);
        }
    }
    None
}

fn item_end(tokens: &[Token], mut at: usize) -> Option<usize> {
    while let Some(token) = tokens.get(at) {
        at = match token.value.as_str() {
            "{" => return closing(tokens, at, "{", "}"),
            "(" => closing(tokens, at, "(", ")")?,
            "[" => closing(tokens, at, "[", "]")?,
            ";" => return Some(at),
            "}" => return None,
            _ => at,
        } + 1;
    }
    None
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
    let mut at = 0;
    while at < tokens.len() {
        let first = at;
        let mut test = false;
        while value(at) == "#" && value(at + 1) == "[" {
            let Some(closed) = closing(&tokens, at + 1, "[", "]") else {
                break;
            };
            let words: Vec<_> = tokens[at..=closed]
                .iter()
                .map(|token| token.value.as_str())
                .collect();
            test |= only_for_tests(&words) || matches!(words.as_slice(), ["#", "[", "test", "]"]);
            at = closed + 1;
        }
        if test && let Some(last) = item_end(&tokens, at) {
            let token = &tokens[last];
            for byte in &mut code[tokens[first].offset..token.offset + token.value.len()] {
                if *byte != b'\n' {
                    *byte = b' ';
                }
            }
            at = last + 1;
        } else if at == first {
            at += 1;
        }
    }
    String::from_utf8(code).expect("blanking complete tokens preserves UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::rustlex::lex;

    #[test]
    fn production_features_in_any_branch_keep_the_item_visible() {
        let test_only = |text| {
            let tokens = lex(text);
            let tokens: Vec<_> = tokens.iter().map(|token| token.value.as_str()).collect();
            only_for_tests(&tokens)
        };
        assert!(!test_only(r#"#[cfg(any(test, feature = "shipped"))]"#));
        assert!(test_only(r#"#[cfg(all(test, not(feature = "shipped")))]"#));
        assert!(test_only(
            r#"#[cfg(any(test, all(feature = "unit-tests", unix)))]"#
        ));
        assert!(!test_only("#[cfg(not(test))]"));
    }
}
