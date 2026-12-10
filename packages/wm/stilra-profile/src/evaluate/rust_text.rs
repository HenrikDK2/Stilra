//! Rust source scanning without a regex engine: the `evaluate.py` patterns `\bfn\s+NAME\b` and
//! `const_value` (a `const NAME: u64` resolved through parent modules and evaluated).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Python regex `\w`.
pub(super) fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// `\b` before byte offset `at` of `text` whose next character is a word character.
fn starts_word(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(is_word)
}

/// `\b` after a word: `rest` does not continue it.
fn ends_word(rest: &str) -> bool {
    !rest.chars().next().is_some_and(is_word)
}

/// `rest` after one or more whitespace characters (`\s+`), or `None`.
fn spaced(rest: &str) -> Option<&str> {
    let trimmed = rest.trim_start();

    (trimmed.len() < rest.len()).then_some(trimmed)
}

/// Python `re.search(rf"\bfn\s+{name}\b", text)`.
pub(super) fn has_fn(text: &str, name: &str) -> bool {
    text.match_indices("fn").any(|(at, _)| {
        starts_word(text, at)
            && spaced(&text[at + 2..])
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(ends_word)
    })
}

/// `file`, then the files of its parent modules (`dir.rs` or `dir/mod.rs`).
fn module_chain(root: &Path, file: &Path) -> Vec<PathBuf> {
    let mut chain = vec![file.to_path_buf()];
    let mut directory = file.parent();

    while let Some(current) = directory {
        if current == root {
            break;
        }

        // The crate root is the parent module of `src/*.rs`.
        if current.file_name().is_some_and(|name| name == "src") {
            let roots = [current.join("lib.rs"), current.join("main.rs")];
            chain.extend(
                roots
                    .into_iter()
                    .filter(|root| root.exists() && root != file),
            );
            break;
        }

        for candidate in [current.with_extension("rs"), current.join("mod.rs")] {
            if candidate.exists() {
                chain.push(candidate);
            }
        }

        directory = current.parent();
    }

    chain
}

/// The expression of the first `\bconst\s+NAME\s*:\s*u64\s*=\s*([^;]+);` in `text`.
fn const_expression<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.match_indices("const").find_map(|(at, _)| {
        if !starts_word(text, at) {
            return None;
        }

        let rest = spaced(&text[at + "const".len()..])?
            .strip_prefix(name)?
            .trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix("u64")?
            .trim_start()
            .strip_prefix('=')?
            .trim_start();
        let end = rest.find(';')?;

        (end > 0).then(|| &rest[..end])
    })
}

/// Value of Rust `const name: u64` defined in `file` or a parent module, or `None`.
pub(super) fn const_value(root: &Path, name: &str, file: &Path, depth: usize) -> Option<i128> {
    for candidate in module_chain(root, file) {
        let text = fs::read_to_string(&candidate).ok()?;

        let Some(expression) = const_expression(&text, name) else {
            continue;
        };

        if depth >= 4 {
            continue;
        }

        let expression = expression.replace("u64::MAX", &u64::MAX.to_string());
        let resolved = substitute(&expression, |inner| {
            const_value(root, inner, &candidate, depth + 1)
                .map_or_else(|| "None".to_owned(), |value| value.to_string())
        });

        return evaluate(&resolved);
    }

    None
}

/// True for a `[A-Z][A-Z_0-9]+` word.
fn is_constant(word: &str) -> bool {
    word.len() >= 2
        && word.starts_with(|character: char| character.is_ascii_uppercase())
        && word.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Start of the `(?:[a-z_]+::)*` path prefix ending at byte `start` of `text`.
fn path_start(text: &str, start: usize) -> usize {
    let mut begin = start;

    while let Some(before) = text[..begin].strip_suffix("::") {
        let segment = before.len()
            - before
                .chars()
                .rev()
                .take_while(|character| is_word(*character))
                .map(char::len_utf8)
                .sum::<usize>();
        let word = &before[segment..];

        if word.is_empty()
            || !word
                .chars()
                .all(|character| character.is_ascii_lowercase() || character == '_')
        {
            break;
        }

        begin = segment;
    }

    begin
}

/// Replace every `(?:[a-z_]+::)*CONSTANT` word with `resolve(CONSTANT)` (resolved once each).
fn substitute(expression: &str, mut resolve: impl FnMut(&str) -> String) -> String {
    let mut cache: HashMap<String, String> = HashMap::new();
    let mut out = String::new();
    let mut copied = 0;
    let mut index = 0;

    while index < expression.len() {
        let rest = &expression[index..];
        let length: usize = rest
            .chars()
            .take_while(|character| is_word(*character))
            .map(char::len_utf8)
            .sum();

        if length == 0 {
            index += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }

        let word = &rest[..length];

        if is_constant(word) {
            let begin = path_start(expression, index).max(copied);
            out.push_str(&expression[copied..begin]);
            let value = cache
                .entry(word.to_owned())
                .or_insert_with(|| resolve(word));
            out.push_str(value);
            copied = index + length;
        }

        index += length;
    }

    out.push_str(&expression[copied..]);

    out
}

/// Python `eval` of an expression made of `[0-9\s()+\-<]` (integers, `+`, `-`, `<<`).
fn evaluate(expression: &str) -> Option<i128> {
    let allowed = |character: char| {
        character.is_ascii_digit() || character.is_whitespace() || "()+-<".contains(character)
    };

    if expression.is_empty() || !expression.chars().all(allowed) {
        return None;
    }

    let mut parser = Parser {
        text: expression.as_bytes(),
        at: 0,
    };

    let value = parser.shift()?;
    parser.skip();

    (parser.at == parser.text.len()).then_some(value)
}

/// Recursive descent over `shift := sum ("<<" sum)*`, `sum := unary (("+"|"-") unary)*`.
struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, token: &[u8]) -> bool {
        self.skip();
        let found = self.text[self.at..].starts_with(token);

        if found {
            self.at += token.len();
        }

        found
    }

    fn shift(&mut self) -> Option<i128> {
        let mut value = self.sum()?;

        while self.eat(b"<<") {
            let amount = u32::try_from(self.sum()?)
                .ok()
                .filter(|amount| *amount < 127)?;
            let shifted = value.checked_shl(amount)?;
            value = (shifted >> amount == value).then_some(shifted)?;
        }

        Some(value)
    }

    fn sum(&mut self) -> Option<i128> {
        let mut value = self.unary()?;

        loop {
            if self.eat(b"+") {
                value = value.checked_add(self.unary()?)?;
            } else if self.eat(b"-") {
                value = value.checked_sub(self.unary()?)?;
            } else {
                return Some(value);
            }
        }
    }

    fn unary(&mut self) -> Option<i128> {
        if self.eat(b"-") {
            return self.unary()?.checked_neg();
        }

        if self.eat(b"+") {
            return self.unary();
        }

        if self.eat(b"(") {
            let value = self.shift()?;
            return self.eat(b")").then_some(value);
        }

        self.skip();
        let digits = self.text[self.at..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let number = std::str::from_utf8(&self.text[self.at..self.at + digits]).ok()?;
        self.at += digits;

        number.parse().ok()
    }
}

#[test]
fn scanners_match_the_python_patterns() {
    assert!(has_fn("pub fn copy_damage(", "copy_damage"));
    assert!(!has_fn("fn copy_damage_rows(", "copy_damage"));
    assert!(!has_fn("defn copy(", "copy"));
    assert_eq!(evaluate("(1 << 60) + 3"), Some((1 << 60) + 3));
    assert_eq!(evaluate("None + 1"), None);
    assert_eq!(
        substitute("super::BASE + Self::B1 + x", |name| name.len().to_string()),
        "4 + Self::2 + x"
    );
}
