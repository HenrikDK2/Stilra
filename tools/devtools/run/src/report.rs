//! What to print for a finished command.

use crate::compiler::{self, Diagnostics};
use crate::diff::Patch;
use crate::kind::Kind;
use crate::log::{self, SUMMARY_BYTES};
use crate::testlog::{self, Tests};
use crate::wrap;
use std::collections::VecDeque;
use std::io::{self, BufRead};

const TAIL: usize = 20;
const WHOLE: usize = 40;
const MAX_LINES: usize = 60;

/// A finished command.
pub struct Run<'a> {
    pub kind: Kind,
    pub command: &'a str,
    pub code: i32,
    pub log_path: &'a str,
    pub seconds: f64,
}

/// Errors and failed tests, within the byte budget even when the first is oversized.
fn failures(diagnostics: Diagnostics, tests: Tests) -> Vec<String> {
    let total = diagnostics.errors.len() + tests.failed.len() + diagnostics.omitted + tests.omitted;
    let blocks = tests.failed.into_iter().map(|test| {
        let mut block = test.name;
        for line in test.output {
            block.push_str("\n  ");
            block.push_str(&line);
        }
        block
    });
    let mut out = Vec::new();
    let mut room = SUMMARY_BYTES;
    for entry in diagnostics.errors.into_iter().chain(blocks) {
        if room < '…'.len_utf8() || (!out.is_empty() && entry.len() > room) {
            break;
        }

        let entry = log::clip(&entry, room);
        room = room.saturating_sub(entry.len() + 1);
        out.push(entry);
    }
    let shown = out.len();
    if shown < total {
        out.push(format!("cut: {} more failures", total - shown));
    }
    out
}

/// Retains the first few lines, and the problems and tail for long failure logs.
#[derive(Default)]
struct Excerpt {
    first: Vec<String>,
    problems: Vec<String>,
    tail: VecDeque<String>,
    total: usize,
}

impl Excerpt {
    fn line(&mut self, line: &str, first_limit: usize, failure: bool) {
        self.total += 1;
        if self.first.len() < first_limit {
            self.first.push(line.to_owned());
        }
        if !failure {
            return;
        }

        if self.tail.len() == TAIL {
            let old = self.tail.pop_front().unwrap_or_default();
            if self.problems.len() < TAIL
                && ["error", "Error", "FAIL", "failed", "panicked"]
                    .iter()
                    .any(|word| old.contains(word))
            {
                self.problems.push(format!("{}: {old}", self.total - TAIL));
            }
        }

        self.tail.push_back(line.to_owned());
    }

    fn failure(self) -> Vec<String> {
        if self.total <= WHOLE {
            return self.first;
        }

        let mut out = self.problems;
        out.push(format!(
            "cut: {} lines; last {TAIL}:",
            self.total - TAIL - out.len()
        ));
        out.extend(self.tail);
        out
    }
}

fn warnings(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => ", 1 warning".to_string(),
        n => format!(", {n} warnings"),
    }
}

impl Run<'_> {
    fn tail_note(&self) -> String {
        format!("({:.1}s) log: {}", self.seconds, self.log_path)
    }

    fn success(&self, what: &str) -> String {
        format!("ok: {}{what} {}", self.command, self.tail_note())
    }

    fn failed(&self, body: Vec<String>, what: &str) -> String {
        let mut lines = body.iter().flat_map(|entry| entry.split('\n'));
        let chosen: Vec<_> = lines.by_ref().take(MAX_LINES).collect();
        let omitted = lines.count();
        let mut result = chosen.join("\n");
        if result.len() > SUMMARY_BYTES {
            result = log::clip(&result, SUMMARY_BYTES);
        }

        if omitted > 0 {
            result.push_str(&format!(
                "\ncut: {omitted} more lines; full output: {}",
                self.log_path
            ));
        }

        if !result.is_empty() {
            result.push('\n');
        }

        result.push_str(&format!(
            "FAILED exit {}: {}{what} {}",
            self.code,
            self.command,
            self.tail_note()
        ));
        result
    }

    pub fn report(&self, reader: impl BufRead) -> io::Result<String> {
        let mut excerpt = Excerpt::default();
        let mut diagnostics = compiler::Parser::default();
        let mut tests = testlog::Parser::default();
        let mut patch = Patch::default();
        let diff = matches!(self.kind, Kind::Diff(_)) && self.code <= 1;
        let git = matches!(self.kind, Kind::Git(_)) && self.code == 0;
        let cargo = matches!(self.kind, Kind::Test | Kind::Build);
        let failure = self.code != 0 && !diff;
        let first = if diff {
            100
        } else if git {
            60
        } else if failure {
            WHOLE
        } else {
            0
        };

        log::lines(reader, |line| {
            excerpt.line(line, first, failure);
            if cargo {
                diagnostics.line(line);
            }
            if self.kind == Kind::Test {
                tests.line(line);
            }
            if diff {
                patch.line(line);
            }
        })?;
        let text = if cargo {
            let diagnostics = diagnostics.finish();
            let tests = tests.finish();
            let mut what = tests
                .summary
                .as_ref()
                .map_or_else(String::new, |s| format!(": {s}"));
            what.push_str(&warnings(diagnostics.warnings));
            if failure {
                let body = failures(diagnostics, tests);
                self.failed(
                    if body.is_empty() {
                        excerpt.failure()
                    } else {
                        body
                    },
                    &what,
                )
            } else {
                self.success(&what)
            }
        } else if failure {
            self.failed(excerpt.failure(), "")
        } else if diff && excerpt.total == 0 {
            if self.code == 1 {
                format!(
                    "differences found (exit 1): {} {}",
                    self.command,
                    self.tail_note()
                )
            } else {
                self.success(": no differences")
            }
        } else if git && excerpt.total == 0 {
            self.success(": nothing to show")
        } else if diff || git {
            let (mut output, cut) = patch.finish().unwrap_or_else(|| {
                let omitted = excerpt.total - excerpt.first.len();
                (
                    excerpt.first.iter().map(|line| wrap::short(line)).collect(),
                    omitted,
                )
            });
            if cut != 0 {
                output.push(format!("cut: {cut} lines; full output: {}", self.log_path));
            }
            output.join("\n")
        } else {
            self.success(&format!(", {} lines", excerpt.total))
        };
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(before: &str, count: usize, after: &str) -> String {
        let all: Vec<String> = (0..count).map(|n| format!("{before}{n}{after}")).collect();
        all.concat()
    }

    fn run(kind: Kind, code: i32, log: &str) -> String {
        Run {
            kind,
            command: "cmd",
            code,
            log_path: "L",
            seconds: 0.0,
        }
        .report(log.as_bytes())
        .unwrap()
    }

    #[test]
    fn success_is_one_line() {
        let out = run(Kind::Other, 0, "a\nb\n");
        assert_eq!(out, "ok: cmd, 2 lines (0.0s) log: L");
        let out = run(Kind::Build, 0, "warning: x\n\n");
        assert_eq!(out, "ok: cmd, 1 warning (0.0s) log: L");
    }

    #[test]
    fn unparsed_cargo_failure_shows_the_log() {
        let out = run(Kind::Build, 101, "no such manifest\n");
        assert!(
            out.starts_with("no such manifest\nFAILED exit 101"),
            "{out}"
        );
    }

    #[test]
    fn long_generic_failure_keeps_problems_and_tail() {
        let mut log = numbered("line ", 100, "\n");
        log.insert_str(0, "an error here\n");
        let out = run(Kind::Other, 1, &log);
        assert!(out.starts_with("1: an error here\ncut: 80 lines; last 20:\nline 80\n"));
        assert_eq!(out.lines().count(), 23);
    }

    #[test]
    fn failures_print_at_most_sixty_lines_and_name_the_log() {
        // Ten failed tests of 20 lines each fit the per-kind caps but not 60 lines.
        let mut log = String::new();
        for t in 0..10 {
            let mut test = vec![format!("        FAIL [   0.001s] pkg t{t}")];
            test.extend((0..20).map(|n| format!("  detail {t} {n}")));
            log.push_str(&test.join("\n"));
            log.push_str("\n\n");
        }
        let out = run(Kind::Test, 100, &log);
        assert!(out.lines().count() <= 62, "{}", out.lines().count());
        assert!(out.contains("more lines; full output: L"), "{out}");
        assert!(out.ends_with("FAILED exit 100: cmd (0.0s) log: L"), "{out}");
    }

    #[test]
    fn many_errors_are_capped_and_counted() {
        let log = numbered("error: number ", 50, "\n\n");
        let out = run(Kind::Build, 101, &log);
        assert!(out.contains("cut: 30 more failures"), "{out}");
    }
}
