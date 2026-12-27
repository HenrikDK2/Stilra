//! rustc and clippy diagnostics, each cut to one line: place, message and labels.

#[derive(Debug, Default, PartialEq)]
pub struct Diagnostics {
    pub errors: Vec<String>,
    pub warnings: usize,
    pub omitted: usize,
}

pub const MAX_ERRORS: usize = 20;

#[derive(Default)]
struct Block {
    error: bool,
    title: String,
    place: String,
    source_line: String,
    primary: Vec<String>,
    other: Vec<String>,
    notes: Vec<String>,
}

/// Cargo's own lines about a failure already reported.
fn is_wrapper(title: &str) -> bool {
    [
        "error: could not compile",
        "error: aborting due",
        "error: test run failed",
        "error: test failed",
        "error: command ",
        "warning: build failed",
    ]
    .iter()
    .any(|p| title.starts_with(p))
        || (title.starts_with("warning: `") && title.contains(" generated "))
}

fn title(line: &str) -> Option<bool> {
    let error = line.starts_with("error:") || line.starts_with("error[");
    let warning = line.starts_with("warning:") || line.starts_with("warning[");
    (error || warning).then_some(error)
}

/// `  |    ^^^ text` as (is the primary marker, text).
fn label(line: &str) -> Option<(bool, &str)> {
    let marks = line
        .trim_start()
        .strip_prefix('|')?
        .trim_start_matches([' ', '|', '_']);
    if !marks.starts_with(['^', '-']) {
        return None;
    }
    let text = marks.trim_start_matches(['^', '-', ' ', '|', '_']);
    // With both markers on a line, the text belongs to the last one.
    let primary = marks[..marks.len() - text.len()].trim_end().ends_with('^');
    (!text.is_empty()).then_some((primary, text))
}

impl Block {
    fn take(&mut self, line: &str) {
        let trimmed = line.trim_start();
        if let Some(place) = trimmed.strip_prefix("--> ") {
            if self.place.is_empty() {
                self.place = place.to_string();
            }
        } else if let Some((primary, text)) = label(line) {
            if primary && self.primary.len() < 2 {
                self.primary.push(text.to_string());
            } else if !primary && self.other.len() < 3 {
                self.other.push(format!("[{}: {text}]", self.source_line));
            }
        } else if let Some(note) = trimmed
            .strip_prefix("= note: ")
            .or_else(|| trimmed.strip_prefix("= help: "))
            .or_else(|| line.strip_prefix("help: "))
        {
            let boilerplate = ["`#[", "`-D ", "for further", "to override "]
                .iter()
                .any(|p| note.starts_with(p));
            if !boilerplate && self.notes.len() < 3 {
                self.notes.push(note.to_string());
            }
        } else if let Some((number, _)) = trimmed.split_once(" |")
            && number.bytes().all(|b| b.is_ascii_digit())
        {
            self.source_line = format!("L{number}");
        }
    }

    fn render(&self) -> String {
        let mut out = String::new();
        if !self.place.is_empty() {
            out = format!("{} ", self.place);
        }
        out.push_str(&self.title);
        for part in self.primary.iter().take(2) {
            out.push_str(": ");
            out.push_str(part);
        }
        for part in self.other.iter().take(3) {
            out.push(' ');
            out.push_str(part);
        }
        // Notes matter when the labels say little.
        let wanted = if self.primary.is_empty() { 3 } else { 1 };
        for note in self.notes.iter().take(wanted) {
            out.push_str("\n    ");
            out.push_str(note);
        }
        out
    }
}

fn finish(block: Option<Block>, found: &mut Diagnostics) {
    let Some(block) = block else { return };
    if block.error {
        let line = crate::log::clip(&block.render(), crate::log::SUMMARY_BYTES);
        // `--all-targets` reports the same problem once per target.
        if !found.errors.contains(&line) {
            if found.errors.len() < MAX_ERRORS {
                found.errors.push(line);
            } else {
                found.omitted += 1;
            }
        }
    } else {
        found.warnings += 1;
    }
}

#[derive(Default)]
pub struct Parser {
    found: Diagnostics,
    block: Option<Block>,
}

impl Parser {
    pub fn line(&mut self, line: &str) {
        if let Some(error) = title(line) {
            finish(self.block.take(), &mut self.found);
            if !is_wrapper(line) {
                self.block = Some(Block {
                    error,
                    title: line.to_string(),
                    ..Block::default()
                });
            }
        } else if line.is_empty() {
            finish(self.block.take(), &mut self.found);
        } else if let Some(block) = &mut self.block {
            block.take(line);
        }
    }

    pub fn finish(mut self) -> Diagnostics {
        finish(self.block, &mut self.found);
        self.found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(log: &str) -> Diagnostics {
        let mut parser = Parser::default();
        log.lines().for_each(|line| parser.line(line));
        parser.finish()
    }

    const LOG: &str = "    Checking fx v0.1.0 (/x)
error[E0308]: mismatched types
 --> src/lib.rs:6:18
  |
6 |     let s: u32 = \"x\";
  |            ---   ^^^ expected `u32`, found `&str`
  |            |
  |            expected due to this

warning: unused variable: `unused`
 --> src/lib.rs:2:9
  |
2 |     let unused = 1;
  |         ^^^^^^ help: prefix it
  |
  = note: `#[warn(unused_variables)]` on by default

warning: `fx` (lib) generated 1 warning
error: could not compile `fx` (lib) due to 1 previous error
";

    #[test]
    fn one_line_per_error_and_a_warning_count() {
        let found = parse(LOG);
        assert_eq!(
            found.errors,
            ["src/lib.rs:6:18 error[E0308]: mismatched types: expected `u32`, found `&str`"]
        );
        assert_eq!(found.warnings, 1);
    }

    #[test]
    fn errors_without_a_place_keep_their_notes_and_duplicates_collapse() {
        let log = "error: linking with `cc` failed\n  = note: mold: missing -lx\n\n";
        let found = parse(&format!("{log}{log}"));
        assert_eq!(
            found.errors,
            ["error: linking with `cc` failed\n    mold: missing -lx"]
        );
        assert_eq!(parse("garbage\n  --> nowhere\n"), Diagnostics::default());
    }
}
