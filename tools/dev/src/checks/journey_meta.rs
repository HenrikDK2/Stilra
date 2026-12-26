//! Static names, risks and paths from journey case definitions.

use crate::common::rustlex::{Kind, Token, lex};

pub(crate) struct Case {
    constant: String,
    base: Option<String>,
    pub(crate) name: Option<String>,
    risk: Option<Option<String>>,
    paths: Option<Option<Vec<String>>>,
    pub(crate) line: usize,
}

impl Case {
    pub(crate) fn risk<'a>(
        &'a self,
        records: impl Fn(&str) -> Option<&'a Case>,
    ) -> Option<&'a str> {
        self.field(records, |case| case.risk.as_ref())?.as_deref()
    }

    pub(crate) fn paths<'a>(
        &'a self,
        records: impl Fn(&str) -> Option<&'a Case>,
    ) -> Option<&'a [String]> {
        self.field(records, |case| case.paths.as_ref())?.as_deref()
    }

    pub(crate) fn constant(&self) -> &str {
        &self.constant
    }

    fn field<'a, T>(
        &'a self,
        records: impl Fn(&str) -> Option<&'a Case>,
        field: impl Fn(&'a Case) -> Option<&'a T>,
    ) -> Option<&'a T> {
        let mut current = self;
        let mut seen = std::collections::BTreeSet::new();
        loop {
            if let Some(value) = field(current) {
                return Some(value);
            }

            let base = current.base.as_deref()?;
            if !seen.insert(base) {
                return None;
            }

            current = records(base)?;
        }
    }
}

fn word(tokens: &[Token], at: usize) -> &str {
    tokens.get(at).map_or("", |token| token.value.as_str())
}

fn groups(tokens: &[Token]) -> impl Iterator<Item = &[Token]> {
    let (mut depth, mut start) = (0usize, 0);
    (0..=tokens.len())
        .filter_map(move |index| {
            let separator = match word(tokens, index) {
                "(" | "[" | "{" => {
                    depth += 1;
                    false
                }
                ")" | "]" | "}" if depth == 0 => true,
                ")" | "]" | "}" => {
                    depth -= 1;
                    false
                }
                "," => depth == 0,
                "" => true,
                _ => false,
            };

            if separator {
                let item = &tokens[start..index];
                start = index + 1;
                return Some(item);
            }
            None
        })
        .filter(|group| !group.is_empty())
}

fn end(tokens: &[Token], opening: &str, closing: &str) -> Option<usize> {
    let mut depth = 1;
    for (index, token) in tokens.iter().enumerate() {
        depth += usize::from(token.value == opening);
        depth -= usize::from(token.value == closing);
        if depth == 0 {
            return Some(index);
        }
    }
    None
}

fn text(token: &Token) -> Option<String> {
    if token.kind != Kind::Str {
        return None;
    }

    let (_, after_open) = token.value.split_once('"')?;
    let (body, _) = after_open.rsplit_once('"')?;
    if !token.value.starts_with('"') {
        return Some(body.to_owned());
    }

    let mut characters = body.chars().peekable();
    let mut result = String::new();
    while let Some(character) = characters.next() {
        let character = if character == '\\' {
            match characters.next()? {
                '\n' => {
                    while characters.peek().is_some_and(|c| c.is_whitespace()) {
                        characters.next();
                    }

                    continue;
                }
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                character => character,
            }
        } else {
            character
        };

        result.push(character);
    }
    Some(result)
}

fn expression(tokens: &[Token]) -> Option<String> {
    match tokens {
        [first] => text(first),
        [name, bang, open, parts @ .., close]
            if name.value == "concat"
                && bang.value == "!"
                && open.value == "("
                && close.value == ")" =>
        {
            groups(parts)
                .map(|part| match part {
                    [literal] => text(literal),
                    _ => None,
                })
                .collect()
        }
        _ => None,
    }
}

fn path_values(tokens: &[Token]) -> Option<Vec<String>> {
    match tokens {
        [reference, open, values @ .., close]
            if reference.value == "&" && open.value == "[" && close.value == "]" =>
        {
            groups(values)
                .map(|part| match part {
                    [literal] => text(literal),
                    _ => None,
                })
                .collect()
        }
        _ => None,
    }
}

fn fields(constant: &str, line: usize, tokens: &[Token]) -> Case {
    let mut case = Case {
        constant: constant.into(),
        base: None,
        name: None,
        risk: None,
        paths: None,
        line,
    };
    for group in groups(tokens) {
        match (word(group, 0), word(group, 1)) {
            (".", ".") if word(group, 2) != "Meta" => {
                case.base = group.last().map(|token| token.value.clone());
            }
            ("name", ":") => case.name = expression(&group[2..]),
            ("risk", ":") => case.risk = Some(expression(&group[2..])),
            ("paths", ":") => case.paths = Some(path_values(&group[2..])),
            _ => {}
        }
    }
    case
}

fn literal_case(tokens: &[Token]) -> Option<Case> {
    if word(tokens, 0) != "const" || word(tokens, 2) != ":" {
        return None;
    }

    let head = tokens
        .iter()
        .take_while(|token| !matches!(token.value.as_str(), "{" | ";"));
    let opening = head.count();
    if opening < 6
        || word(tokens, opening - 3) != "Meta"
        || word(tokens, opening - 2) != "="
        || word(tokens, opening - 1) != "Meta"
        || word(tokens, opening) != "{"
    {
        return None;
    }

    let body = &tokens[opening + 1..];
    let closing = end(body, "{", "}")?;
    Some(fields(word(tokens, 1), tokens[0].line, &body[..closing]))
}

fn macro_cases(tokens: &[Token]) -> impl Iterator<Item = Case> {
    // All current local meta! macros share the constant, name, risk argument contract.
    let template = tokens
        .windows(4)
        .position(|chunk| {
            (
                word(chunk, 0),
                word(chunk, 1),
                word(chunk, 2),
                word(chunk, 3),
            ) == ("macro_rules", "!", "meta", "{")
        })
        .and_then(|index| {
            let body = &tokens[index + 4..];
            let length = end(body, "{", "}")?;
            let opening = body[..length]
                .windows(2)
                .position(|tokens| word(tokens, 0) == "Meta" && word(tokens, 1) == "{")?
                + 2;
            let close = opening + end(&body[opening..], "{", "}")?;
            Some(&body[opening..close])
        });

    tokens.iter().enumerate().filter_map(move |(index, token)| {
        let template = template?;
        let call = &tokens[index..];
        if token.value != "meta" || word(call, 1) != "!" || word(call, 2) != "(" {
            return None;
        }

        let length = end(&call[3..], "(", ")")?;
        let mut args = groups(&call[3..3 + length]);
        let constant = args.next()?.first()?.value.as_str();
        let mut case = fields(constant, token.line, template);
        case.name = args.next().and_then(expression);
        case.risk = Some(args.next().and_then(expression));
        Some(case)
    })
}

pub(crate) fn cases(source: &str) -> Vec<Case> {
    if !source.contains("Meta") {
        return Vec::new();
    }

    let tokens: Vec<_> = lex(source)
        .into_iter()
        .filter(|token| !matches!(token.kind, Kind::Doc | Kind::Cmt))
        .collect();
    tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.value == "const")
        .filter_map(|(index, _)| literal_case(&tokens[index..]))
        .chain(macro_cases(&tokens))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_case_uses_its_own_risk_and_paths_before_inheritance() {
        let definitions = cases(
            r#"
            const FIRST: Meta = Meta {
                name: "first", risk: "load the expected item", paths: &["one"], ..Meta::DEFAULT
            };
            const SECOND: Meta = Meta {
                name: "second", risk: "bad", paths: &["two", "three"], ..FIRST
            };
            const THIRD: Meta = Meta { name: "third", ..FIRST };
            macro_rules! meta { ($c:ident, $n:literal, $r:literal) => {
                const $c: Meta = Meta { name: $n, risk: $r, paths: &["four"], ..FIRST };
            }}
            meta!(FOURTH, "fourth", "close the active tab");
        "#,
        );
        let lookup = |key: &str| definitions.iter().find(|case| case.constant() == key);
        assert_eq!(definitions.len(), 4);
        assert_eq!(definitions[0].paths(lookup).unwrap(), ["one"]);
        assert_eq!(definitions[1].risk(lookup), Some("bad"));
        assert_eq!(definitions[1].paths(lookup).unwrap(), ["two", "three"]);
        assert_eq!(definitions[2].risk(lookup), Some("load the expected item"));
        assert_eq!(definitions[2].paths(lookup).unwrap(), ["one"]);
        assert_eq!(definitions[3].risk(lookup), Some("close the active tab"));
        assert_eq!(definitions[3].paths(lookup).unwrap(), ["four"]);
    }
}
