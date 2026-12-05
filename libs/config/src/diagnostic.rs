//! A configuration problem and its rendering for the terminal.

/// A configuration problem at a span of one source line.
///
/// ```
/// use shared_config::{Line, Word};
///
/// let line = Line { number: 2, source: "mode = fil" };
/// let problem = Word { line, text: &line.source[7..10] }.unknown("a mode", &["fill", "fit"]);
/// let text = problem.format("config");
/// assert!(text.starts_with("config:2:8: 'fil' is not a mode."));
/// assert!(text.ends_with("did you mean 'fill'?"));
/// ```
#[derive(Debug)]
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
            .map(|s| format!("\ndid you mean '{s}'?"))
            .unwrap_or_default();
        let indent: String = self
            .source
            .chars()
            .take(self.column - 1)
            .map(|c| if c == '\t' { c } else { ' ' })
            .collect();

        format!(
            "{file}:{}:{}: {}\n{}\n{indent}{}\nexpected {}{suggestion}",
            self.line,
            self.column,
            self.message,
            self.source,
            "^".repeat(self.width),
            self.expected
        )
    }
}
