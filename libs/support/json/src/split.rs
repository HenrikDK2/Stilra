//! Lazy parsing of one large array member of a top-level object (`traceEvents`): the rest of
//! the object is parsed, the array elements are only located, and each is parsed on demand.
//! Keeps peak memory near the input size instead of the whole parsed tree.

use std::ops::Range;

use super::parse::{ParseError, Parser, parse};
use super::value::{Dict, Value};

/// An object without its split-out array, and the byte ranges of that array's elements.
pub type Split = (Value, Option<Vec<Range<usize>>>);

/// Parse the object `text`, leaving out member `key` when it is an array; return the object
/// and the byte ranges of that array's elements (`None` when the member is absent or no array).
pub fn parse_split(text: &[u8], key: &str) -> Result<Split, ParseError> {
    let mut parser = Parser {
        text,
        at: 0,
        depth: 0,
    };
    parser.space();

    if text.get(parser.at) != Some(&b'{') {
        return parse(text).map(|value| (value, None));
    }

    parser.at += 1;
    let mut dict = Dict::new();
    let mut ranges = None;
    parser.space();

    if text.get(parser.at) == Some(&b'}') {
        parser.at += 1;
        return finish(parser, Value::Dict(dict), ranges);
    }

    loop {
        parser.space();

        if text.get(parser.at) != Some(&b'"') {
            return Err(parser.error("expected a key"));
        }

        let name = parser.string()?;
        parser.space();

        if text.get(parser.at) != Some(&b':') {
            return Err(parser.error("expected ':'"));
        }

        parser.at += 1;
        parser.space();

        if name == key && (ranges.is_some() || dict.contains_key(key)) {
            return Err(parser.error("duplicate split member"));
        }

        if name == key && text.get(parser.at) == Some(&b'[') {
            ranges = Some(elements(&mut parser)?);
        } else {
            let value = parser.value()?;
            dict.insert(name, value);
        }

        parser.space();

        match text.get(parser.at) {
            Some(b',') => parser.at += 1,
            Some(b'}') => {
                parser.at += 1;
                return finish(parser, Value::Dict(dict), ranges);
            }
            _ => return Err(parser.error("expected ',' or '}'")),
        }
    }
}

/// Parse one element located by [`parse_split`].
pub fn parse_range(text: &[u8], range: Range<usize>) -> Result<Value, ParseError> {
    let offset = range.start;
    parse(text.get(range).ok_or(ParseError {
        offset,
        what: "invalid element range",
    })?)
}

fn finish(
    mut parser: Parser<'_>,
    value: Value,
    ranges: Option<Vec<Range<usize>>>,
) -> Result<Split, ParseError> {
    parser.space();

    if parser.at != parser.text.len() {
        return Err(parser.error("trailing data"));
    }

    Ok((value, ranges))
}

fn elements(parser: &mut Parser<'_>) -> Result<Vec<Range<usize>>, ParseError> {
    parser.at += 1;
    let mut ranges = Vec::new();
    parser.space();

    if parser.text.get(parser.at) == Some(&b']') {
        parser.at += 1;
        return Ok(ranges);
    }

    loop {
        parser.space();
        let start = parser.at;
        skip(parser)?;
        if start == parser.at {
            return Err(parser.error("expected array element"));
        }

        ranges.push(start..parser.at);
        parser.space();

        match parser.text.get(parser.at) {
            Some(b',') => parser.at += 1,
            Some(b']') => {
                parser.at += 1;
                return Ok(ranges);
            }
            _ => return Err(parser.error("expected ',' or ']'")),
        }
    }
}

/// Step over one value without building it; validation happens when the range is parsed.
fn skip(parser: &mut Parser<'_>) -> Result<(), ParseError> {
    let text = parser.text;
    let mut depth = 0usize;

    loop {
        match text.get(parser.at) {
            None => return Err(parser.error("unexpected end")),
            Some(b'"') => {
                parser.at += 1;

                loop {
                    match text.get(parser.at) {
                        None => return Err(parser.error("unterminated string")),
                        Some(b'\\') => parser.at += 2,
                        Some(b'"') => break,
                        Some(_) => parser.at += 1,
                    }
                }

                parser.at += 1;
            }
            Some(b'{' | b'[') => {
                depth += 1;
                parser.at += 1;
            }
            Some(b'}' | b']') if depth > 0 => {
                depth -= 1;
                parser.at += 1;
            }
            Some(b',' | b'}' | b']') if depth == 0 => return Ok(()),
            Some(_) => parser.at += 1,
        }

        if depth == 0 && matches!(text.get(parser.at), Some(b',' | b']' | b'}') | None) {
            return Ok(());
        }
    }
}
