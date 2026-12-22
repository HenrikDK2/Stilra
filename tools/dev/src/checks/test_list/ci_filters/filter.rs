//! The part of nextest's filter language that the workflows use.

use super::Test;
use crate::common::Result;

pub enum Filter {
    Any(Vec<Filter>),
    All(Vec<Filter>),
    Not(Box<Filter>),
    Term(Term),
}

pub struct Term {
    text: String,
    field: Field,
    matcher: Matcher,
}

#[derive(Clone, Copy)]
enum Field {
    Test,
    Package,
    BinaryId,
    Binary,
    Kind,
}

enum Matcher {
    Equal(String),
    Contains(String),
}

impl Term {
    fn parse(field: &str, argument: &str) -> Result<Self> {
        let text = format!("{field}({argument})");
        let field = match field {
            "test" => Field::Test,
            "package" => Field::Package,
            "binary_id" => Field::BinaryId,
            "binary" => Field::Binary,
            "kind" => Field::Kind,
            _ => return Err(format!("`{text}` is not supported by check-ci-filters")),
        };
        let argument = argument.trim();
        let matcher = if argument.starts_with(['/', '#']) || argument.contains(['*', '?', '[']) {
            return Err(format!("`{text}`: check-ci-filters reads no pattern"));
        } else if let Some(exact) = argument.strip_prefix('=') {
            Matcher::Equal(exact.into())
        } else if let Some(part) = argument.strip_prefix('~') {
            Matcher::Contains(part.into())
        } else if matches!(field, Field::Test) {
            Matcher::Contains(argument.into())
        } else {
            Matcher::Equal(argument.into())
        };

        Ok(Self {
            text,
            field,
            matcher,
        })
    }

    fn matches(&self, test: &Test) -> bool {
        let value = match self.field {
            Field::Test => &test.name,
            Field::Package => &test.package,
            Field::BinaryId => &test.binary_id,
            Field::Binary => &test.binary,
            Field::Kind => &test.kind,
        };

        match &self.matcher {
            Matcher::Equal(whole) => value == whole,
            Matcher::Contains(part) => value.contains(part.as_str()),
        }
    }
}

impl Filter {
    fn matches(&self, test: &Test) -> bool {
        match self {
            Self::Any(parts) => parts.iter().any(|part| part.matches(test)),
            Self::All(parts) => parts.iter().all(|part| part.matches(test)),
            Self::Not(part) => !part.matches(test),
            Self::Term(term) => term.matches(test),
        }
    }

    /// The terms that match none of `tests`, where only those tests count that the parts joined
    /// to a term with `&` match too. A `kind` may be absent: it names no test.
    pub fn dead_terms(&self, tests: &[&Test]) -> Vec<&str> {
        match self {
            Self::Term(term) => {
                let alive = matches!(term.field, Field::Kind)
                    || tests.iter().any(|test| term.matches(test));

                (!alive).then_some(term.text.as_str()).into_iter().collect()
            }
            Self::Not(part) => part.dead_terms(tests),
            Self::Any(parts) => parts
                .iter()
                .flat_map(|part| part.dead_terms(tests))
                .collect(),
            Self::All(parts) => (0..parts.len())
                .flat_map(|at| {
                    let left: Vec<&Test> = tests
                        .iter()
                        .copied()
                        .filter(|test| {
                            parts
                                .iter()
                                .enumerate()
                                .all(|(other, part)| other == at || part.matches(test))
                        })
                        .collect();

                    parts[at].dead_terms(&left)
                })
                .collect(),
        }
    }
}

/// `|` binds weaker than `&`, `not` stronger than both.
pub fn parse(text: &str) -> Result<Filter> {
    let mut parser = Parser { rest: text.trim() };
    let filter = parser.any()?;

    if parser.rest.is_empty() {
        Ok(filter)
    } else {
        Err(format!("filter not understood at `{}`", parser.rest))
    }
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        let Some(rest) = self.rest.strip_prefix(token) else {
            return false;
        };
        self.rest = rest.trim_start();

        true
    }

    fn any(&mut self) -> Result<Filter> {
        let mut parts = vec![self.all()?];

        while self.eat("|") {
            parts.push(self.all()?);
        }

        Ok(Filter::Any(parts))
    }

    fn all(&mut self) -> Result<Filter> {
        let mut parts = vec![self.one()?];

        while self.eat("&") {
            parts.push(self.one()?);
        }

        Ok(Filter::All(parts))
    }

    fn one(&mut self) -> Result<Filter> {
        if self.eat("not ") {
            return Ok(Filter::Not(Box::new(self.one()?)));
        }

        if self.eat("(") {
            let inner = self.any()?;

            return if self.eat(")") {
                Ok(inner)
            } else {
                Err(format!("filter: `)` missing at `{}`", self.rest))
            };
        }

        let term = self
            .rest
            .split_once('(')
            .and_then(|(field, rest)| Some((field, rest.split_once(')')?)));
        let Some((field, (argument, rest))) = term else {
            return Err(format!("filter not understood at `{}`", self.rest));
        };
        self.rest = rest.trim_start();

        Term::parse(field.trim(), argument).map(Filter::Term)
    }
}
