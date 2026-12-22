//! A configuration problem and its rendering for the terminal.

/// A configuration problem at a span of one source line.
///
/// ```text
/// use stilra_config::{Line, Word};
///
/// let line = Line { number: 2, source: "mode = fil" };
/// let problem = Word { line, text: &line.source[7..10] }.unknown("a mode", &["fill", "fit"]);
/// let text = problem.format("config");
/// assert!(text.starts_with("config:2:8: 'fil' is not a mode."));
/// assert!(text.contains("Did you mean 'fill'?"));
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column, counted in characters.
    pub column: usize,
    /// Span width in characters, at least 1.
    pub width: usize,
    pub source: String,
    pub message: String,
    pub expected: String,
    pub suggestion: Option<String>,
}

impl Diagnostic {
    /// A line that is not valid UTF-8, pointing at the first bad character.
    pub fn encoding(line: usize, column: usize, source: &str) -> Self {
        Self {
            line,
            column,
            width: 1,
            source: source.into(),
            message: "This character is not valid UTF-8.".into(),
            expected: "text saved as UTF-8".into(),
            suggestion: None,
        }
    }

    /// Renders the diagnostic with the source line and a `^` marker under the span.
    pub fn format(&self, file: &str) -> String {
        let suggestion = self
            .suggestion
            .as_ref()
            .map(|s| format!("\nDid you mean '{s}'?"))
            .unwrap_or_default();
        let indent: String = self
            .source
            .chars()
            .take(self.column - 1)
            .map(|c| if c == '\t' { c } else { ' ' })
            .collect();

        format!(
            "{file}:{}:{}: {}\n{}\n{indent}{}{suggestion}\nExpected: {}.",
            self.line,
            self.column,
            self.message,
            self.source,
            "^".repeat(self.width),
            self.expected.trim_end_matches('.')
        )
    }
}

/// Parse UTF-8 bytes and merge encoding problems with parser diagnostics.
/// On invalid UTF-8, parse a lossy view for diagnostics and reject the value.
///
/// ```text
/// use stilra_config::parse_utf8;
///
/// let errors = parse_utf8(b"name = \xff", |_| Ok(())).unwrap_err();
/// assert_eq!((errors[0].line, errors[0].column), (1, 8));
/// ```
pub fn parse_utf8<Value>(
    bytes: &[u8],
    parse: impl FnOnce(&str) -> Result<Value, Vec<Diagnostic>>,
) -> Result<Value, Vec<Diagnostic>> {
    if let Ok(source) = std::str::from_utf8(bytes) {
        return parse(source);
    }

    let lossy = String::from_utf8_lossy(bytes);
    let mut errors = parse(&lossy).err().unwrap_or_default();

    for (index, line) in bytes.split(|&byte| byte == b'\n').enumerate() {
        let mut column = 1;

        for chunk in line.utf8_chunks() {
            column += chunk.valid().chars().count();

            if !chunk.invalid().is_empty() {
                errors.push(Diagnostic::encoding(
                    index + 1,
                    column,
                    &String::from_utf8_lossy(line),
                ));
                column += 1;
            }
        }
    }

    errors.sort_by_key(|diagnostic| (diagnostic.line, diagnostic.column));
    Err(errors)
}
