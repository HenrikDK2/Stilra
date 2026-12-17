//! Strict TOML 1.0 documents for Cargo manifests, configuration and lock files, as `Json`.
//! Anything outside the supported subset, and every case where the redefinition rules are
//! subtle, is an error: callers treat errors like Python's `tomllib` failures or ineligibility.

use crate::json::Json;
use crate::toml_lex::{Fail, Lexer};

enum Node {
    Value(Json),
    Table(Table),
    /// Array of tables from `[[header]]`.
    Tables(Vec<Table>),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Parent of a header, not yet defined itself.
    Implicit,
    Header,
    Dotted,
    Inline,
}

struct Table {
    entries: Vec<(Vec<u8>, Node)>,
    kind: Kind,
}

impl Table {
    fn new(kind: Kind) -> Self {
        Table {
            entries: Vec::new(),
            kind,
        }
    }

    fn slot(&mut self, key: &[u8]) -> Option<&mut Node> {
        self.entries
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, node)| node)
    }

    fn json(self) -> Json {
        Json::Obj(
            self.entries
                .into_iter()
                .map(|(key, node)| (key, node.json()))
                .collect(),
        )
    }
}

impl Node {
    fn json(self) -> Json {
        match self {
            Node::Value(value) => value,
            Node::Table(table) => table.json(),
            Node::Tables(tables) => Json::Arr(tables.into_iter().map(Table::json).collect()),
        }
    }
}

/// Parse a UTF-8 TOML document into a JSON object.
pub fn parse(source: &[u8]) -> Result<Json, Fail> {
    let text = std::str::from_utf8(source).map_err(|_| "TOML is not UTF-8".to_string())?;
    let text = text.replace("\r\n", "\n");
    let mut lexer = Lexer {
        text: text.as_bytes(),
        at: 0,
    };
    let mut root = Table::new(Kind::Header);
    let mut path: Vec<Vec<u8>> = Vec::new();
    loop {
        lexer.blank()?;
        match lexer.peek() {
            None => return Ok(root.json()),
            Some(b'[') => path = header(&mut lexer, &mut root)?,
            Some(_) => {
                let table = walk(&mut root, &path).ok_or_else(|| "invalid table".to_string())?;
                pair(&mut lexer, table)?;
                lexer.line_end()?;
            }
        }
    }
}

/// The table a section path names (the last element of arrays of tables).
fn walk<'a>(root: &'a mut Table, path: &[Vec<u8>]) -> Option<&'a mut Table> {
    let mut table = root;
    for key in path {
        table = match table.slot(key)? {
            Node::Table(next) => next,
            Node::Tables(items) => items.last_mut()?,
            Node::Value(_) => return None,
        };
    }
    Some(table)
}

fn header(lexer: &mut Lexer, root: &mut Table) -> Result<Vec<Vec<u8>>, Fail> {
    let array = lexer.starts(b"[[");
    lexer.at += if array { 2 } else { 1 };
    lexer.spaces();
    let key = lexer.key()?;
    lexer.spaces();
    let close: &[u8] = if array { b"]]" } else { b"]" };
    if !lexer.starts(close) {
        return lexer.fail("expected ']' after table header");
    }
    lexer.at += close.len();
    lexer.line_end()?;
    let (last, parents) = key.split_last().expect("keys have a part");
    let mut table = root;
    for part in parents {
        if table.slot(part).is_none() {
            table
                .entries
                .push((part.clone(), Node::Table(Table::new(Kind::Implicit))));
        }
        table = match table.slot(part) {
            Some(Node::Table(next)) if matches!(next.kind, Kind::Implicit | Kind::Header) => next,
            Some(Node::Tables(items)) => items.last_mut().expect("arrays of tables are non-empty"),
            _ => return lexer.fail("cannot extend this value with a table header"),
        };
    }
    match (table.slot(last), array) {
        (None, false) => {
            table
                .entries
                .push((last.clone(), Node::Table(Table::new(Kind::Header))));
        }
        (None, true) => {
            table
                .entries
                .push((last.clone(), Node::Tables(vec![Table::new(Kind::Header)])));
        }
        (Some(Node::Table(existing)), false) if existing.kind == Kind::Implicit => {
            existing.kind = Kind::Header;
        }
        (Some(Node::Tables(items)), true) => items.push(Table::new(Kind::Header)),
        _ => return lexer.fail("table or key defined twice"),
    }
    Ok(key)
}

/// `key = value` into `table`, creating dotted intermediate tables.
fn pair(lexer: &mut Lexer, table: &mut Table) -> Result<(), Fail> {
    let key = lexer.key()?;
    lexer.spaces();
    if lexer.peek() != Some(b'=') {
        return lexer.fail("expected '=' after a key");
    }
    lexer.at += 1;
    lexer.spaces();
    let value = value(lexer)?;
    let (last, parents) = key.split_last().expect("keys have a part");
    let mut table = table;
    for part in parents {
        if table.slot(part).is_none() {
            table
                .entries
                .push((part.clone(), Node::Table(Table::new(Kind::Dotted))));
        }
        table = match table.slot(part) {
            Some(Node::Table(next)) if next.kind == Kind::Dotted => next,
            _ => return lexer.fail("cannot extend this value with a dotted key"),
        };
    }
    if table.slot(last).is_some() {
        return lexer.fail("key defined twice");
    }
    table.entries.push((last.clone(), value));
    Ok(())
}

fn value(lexer: &mut Lexer) -> Result<Node, Fail> {
    Ok(Node::Value(match lexer.peek() {
        Some(b'"') => Json::Str(lexer.basic()?),
        Some(b'\'') => Json::Str(lexer.literal()?),
        Some(b'[') => array(lexer)?,
        Some(b'{') => return inline(lexer).map(Node::Table),
        Some(_) => lexer.scalar()?,
        None => return lexer.fail("expected a value"),
    }))
}

fn array(lexer: &mut Lexer) -> Result<Json, Fail> {
    lexer.at += 1;
    let mut items = Vec::new();
    loop {
        lexer.blank()?;
        if lexer.peek() == Some(b']') {
            lexer.at += 1;
            return Ok(Json::Arr(items));
        }
        items.push(value(lexer)?.json());
        lexer.blank()?;
        match lexer.peek() {
            Some(b',') => lexer.at += 1,
            Some(b']') => {}
            _ => return lexer.fail("expected ',' or ']' in an array"),
        }
    }
}

fn inline(lexer: &mut Lexer) -> Result<Table, Fail> {
    lexer.at += 1;
    let mut table = Table::new(Kind::Inline);
    lexer.spaces();
    if lexer.peek() == Some(b'}') {
        lexer.at += 1;
        return Ok(table);
    }
    loop {
        lexer.spaces();
        pair(lexer, &mut table)?;
        lexer.spaces();
        match lexer.peek() {
            Some(b',') => lexer.at += 1,
            Some(b'}') => {
                lexer.at += 1;
                return Ok(table);
            }
            _ => return lexer.fail("expected ',' or '}' in an inline table"),
        }
    }
}

#[cfg(test)]
mod tests;
