//! TOML subset: tables, arrays of tables, strings, integers, floats, booleans, arrays and
//! inline tables, comments. No multi-line strings, dates or dotted keys. Enough for
//! Cargo.lock and the checked-in registers.

use super::Result;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Arr(Vec<Value>),
    Table(Vec<(String, Value)>),
}

static MISSING: Value = Value::Arr(Vec::new());

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Table(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(number) => Some(*number),
            _ => None,
        }
    }

    /// Elements of an array; empty for anything else (including a missing key).
    pub fn items(&self) -> &[Value] {
        match self {
            Value::Arr(items) => items,
            _ => &[],
        }
    }

    /// The array under `key`, or an empty one.
    pub fn list(&self, key: &str) -> &[Value] {
        self.get(key).unwrap_or(&MISSING).items()
    }

    pub fn str_of(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::as_str)
    }
}

/// Parse a document into a root table.
pub fn parse(text: &str) -> Result<Value> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        at: 0,
        line: 1,
    };
    let mut root: Vec<(String, Value)> = Vec::new();
    let mut path: Vec<(String, bool)> = Vec::new();

    loop {
        parser.skip_blank();

        if parser.at >= parser.chars.len() {
            return Ok(Value::Table(root));
        }

        if parser.peek() == Some('[') {
            path = parser.header(&mut root)?;
            continue;
        }

        let key = parser.key()?;
        parser.expect('=')?;
        parser.skip_inline();
        let value = parser.value()?;
        table_at(&mut root, &path).push((key, value));
    }
}

/// The table the next key belongs to: walk `path`, entering the last element of arrays.
fn table_at<'a>(
    root: &'a mut Vec<(String, Value)>,
    path: &[(String, bool)],
) -> &'a mut Vec<(String, Value)> {
    let mut current = root;

    for (name, _) in path {
        let index = current.iter().rposition(|(k, _)| k == name).unwrap_or(0);
        current = match &mut current[index].1 {
            Value::Table(fields) => fields,
            Value::Arr(items) => match items.last_mut() {
                Some(Value::Table(fields)) => fields,
                _ => unreachable!("headers create tables"),
            },
            _ => unreachable!("headers create tables"),
        };
    }

    current
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    line: usize,
}

impl Parser {
    fn error(&self, what: &str) -> String {
        format!("toml: {what} at line {}", self.line)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;

        if c == '\n' {
            self.line += 1;
        }

        Some(c)
    }

    fn expect(&mut self, want: char) -> Result<()> {
        self.skip_inline();

        if self.bump() == Some(want) {
            return Ok(());
        }

        Err(self.error(&format!("expected {want:?}")))
    }

    fn skip_inline(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.at += 1;
        }
    }

    /// Whitespace, newlines and comments.
    fn skip_blank(&mut self) {
        while let Some(c) = self.peek() {
            if c == '#' {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.at += 1;
                }
            } else if c.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn key(&mut self) -> Result<String> {
        self.skip_inline();

        if matches!(self.peek(), Some('"' | '\'')) {
            return self.string();
        }

        let start = self.at;

        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            self.at += 1;
        }

        if start == self.at {
            return Err(self.error("expected key"));
        }

        Ok(self.chars[start..self.at].iter().collect())
    }

    /// `[a.b]` or `[[a.b]]`; creates the tables and returns the new path.
    fn header(&mut self, root: &mut Vec<(String, Value)>) -> Result<Vec<(String, bool)>> {
        self.bump();
        let array = self.peek() == Some('[');

        if array {
            self.bump();
        }

        let mut names = vec![self.key()?];

        while self.peek() == Some('.') {
            self.bump();
            names.push(self.key()?);
        }

        self.expect(']')?;

        if array {
            self.expect(']')?;
        }

        let mut path: Vec<(String, bool)> = Vec::new();
        let last = names.len() - 1;

        for (index, name) in names.into_iter().enumerate() {
            let fields = table_at(root, &path);
            let creates_array = array && index == last;

            match fields.iter_mut().rfind(|(k, _)| *k == name) {
                Some((_, Value::Arr(items))) if creates_array => {
                    items.push(Value::Table(Vec::new()))
                }
                Some(_) if !creates_array => {}
                _ if creates_array => {
                    fields.push((name.clone(), Value::Arr(vec![Value::Table(Vec::new())])))
                }
                _ => fields.push((name.clone(), Value::Table(Vec::new()))),
            }

            path.push((name, creates_array));
        }

        Ok(path)
    }

    fn string(&mut self) -> Result<String> {
        let quote = self.bump().ok_or_else(|| self.error("expected string"))?;
        let mut out = String::new();

        loop {
            match self.bump() {
                None | Some('\n') => return Err(self.error("unterminated string")),
                Some(c) if c == quote => return Ok(out),
                Some('\\') if quote == '"' => out.push(self.escape()?),
                Some(c) => out.push(c),
            }
        }
    }

    fn escape(&mut self) -> Result<char> {
        let c = self.bump().ok_or_else(|| self.error("bad escape"))?;

        Ok(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'u' | 'U' => {
                let count = if c == 'u' { 4 } else { 8 };
                let hex: String = (0..count).filter_map(|_| self.bump()).collect();

                u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| self.error("bad escape"))?
            }
            other => other,
        })
    }

    fn value(&mut self) -> Result<Value> {
        match self.peek() {
            Some('"' | '\'') => Ok(Value::Str(self.string()?)),
            Some('[') => self.array(),
            Some('{') => self.inline_table(),
            Some(_) => self.scalar(),
            None => Err(self.error("expected value")),
        }
    }

    fn scalar(&mut self) -> Result<Value> {
        let start = self.at;

        while self
            .peek()
            .is_some_and(|c| !matches!(c, ',' | ']' | '}' | '#' | '\n') && !c.is_whitespace())
        {
            self.at += 1;
        }

        let word: String = self.chars[start..self.at].iter().collect();
        let plain = word.replace('_', "");

        match word.as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => plain
                .parse()
                .map(Value::Int)
                .or_else(|_| plain.parse().map(Value::Float))
                .map_err(|_| self.error(&format!("bad value {word:?}"))),
        }
    }

    fn array(&mut self) -> Result<Value> {
        self.bump();
        let mut items = Vec::new();

        loop {
            self.skip_blank();

            if self.peek() == Some(']') {
                self.bump();
                return Ok(Value::Arr(items));
            }

            items.push(self.value()?);
            self.skip_blank();

            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some(']') => {}
                _ => return Err(self.error("expected , or ]")),
            }
        }
    }

    fn inline_table(&mut self) -> Result<Value> {
        self.bump();
        let mut fields = Vec::new();

        loop {
            self.skip_blank();

            if self.peek() == Some('}') {
                self.bump();
                return Ok(Value::Table(fields));
            }

            let key = self.key()?;
            self.expect('=')?;
            self.skip_inline();
            fields.push((key, self.value()?));
            self.skip_blank();

            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some('}') => {}
                _ => return Err(self.error("expected , or }")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn reads_tables_arrays_of_tables_and_inline_values() {
        let text = "# c\nname = \"x\" # tail\n[[package]]\nname = \"a\"\nn = 3\n[[package]]\nname = \"b\"\nsource = 's'\n\
                    list = [\n  { k = \"v\", by = [\"p\", \"q\"] },\n]\n[meta]\nok = true\n";
        let doc = parse(text).unwrap();
        let packages = doc.list("package");

        assert_eq!(doc.str_of("name"), Some("x"));
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].get("n").unwrap().as_int(), Some(3));
        assert_eq!(packages[1].str_of("source"), Some("s"));
        assert_eq!(packages[1].list("list")[0].list("by").len(), 2);
        assert!(parse("a = [1,").is_err());
    }
}
