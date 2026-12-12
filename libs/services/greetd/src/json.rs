//! The protocol's string-valued JSON response objects.

use std::{collections::BTreeMap, fmt::Write};

pub(super) fn quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quote_into(&mut quoted, text);
    quoted
}

pub(super) fn quote_into(quoted: &mut String, text: &str) {
    quoted.push('"');

    for character in text.chars() {
        match character {
            '"' | '\\' => {
                quoted.push('\\');
                quoted.push(character);
            }
            '\0'..='\u{1f}' => write!(quoted, "\\u{:04x}", character as u32).unwrap(),
            _ => quoted.push(character),
        }
    }

    quoted.push('"');
}

pub(super) fn object(mut source: &str) -> Option<BTreeMap<String, String>> {
    source = token(source, '{')?;
    let mut fields = BTreeMap::new();

    loop {
        let name = string(&mut source)?;
        source = token(source, ':')?;

        if fields.insert(name, string(&mut source)?).is_some() {
            return None;
        }

        if let Some(tail) = token(source, '}') {
            return tail.trim().is_empty().then_some(fields);
        }

        source = token(source, ',')?;
    }
}

fn token(source: &str, character: char) -> Option<&str> {
    source.trim_start().strip_prefix(character)
}

fn string(source: &mut &str) -> Option<String> {
    *source = token(source, '"')?;
    let mut decoded = String::new();
    let mut chars = source.chars();

    loop {
        match chars.next()? {
            '"' => {
                *source = chars.as_str();
                return Some(decoded);
            }
            '\\' => decoded.push(escape(&mut chars)?),
            '\0'..='\u{1f}' => return None,
            character => decoded.push(character),
        }
    }
}

fn escape(chars: &mut std::str::Chars<'_>) -> Option<char> {
    Some(match chars.next()? {
        character @ ('"' | '/' | '\\') => character,
        'b' => '\u{8}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'u' => return unicode(chars),
        _ => return None,
    })
}

fn unicode(chars: &mut std::str::Chars<'_>) -> Option<char> {
    let first = hex4(chars)?;

    if !(0xd800..=0xdbff).contains(&first) {
        return char::from_u32(first);
    }

    if chars.next()? != '\\' || chars.next()? != 'u' {
        return None;
    }

    let second = hex4(chars)?;

    if !(0xdc00..=0xdfff).contains(&second) {
        return None;
    }

    char::from_u32(0x10000 + ((first - 0xd800) << 10) + second - 0xdc00)
}

fn hex4(chars: &mut std::str::Chars<'_>) -> Option<u32> {
    (0..4).try_fold(0, |value, _| Some(value * 16 + chars.next()?.to_digit(16)?))
}
