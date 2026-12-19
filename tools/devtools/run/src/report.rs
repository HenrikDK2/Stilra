//! What to print for a finished command.

use crate::compiler::{self, Diagnostics};
use crate::diff;
use crate::kind::Kind;
use crate::testlog::{self, Failed, Tests};
use crate::wrap;

const MAX_ERRORS: usize = 20;
const MAX_TESTS: usize = 10;
const TEST_LINES: usize = 20;
const MAX_BYTES: usize = 6000;
const TAIL: usize = 20;
const WHOLE: usize = 40;
/// Most failure lines printed, before the final status line.
const MAX_LINES: usize = 60;

/// A finished command.
pub struct Run<'a> {
    pub kind: Kind,
    /// The command line, for the summary.
    pub command: &'a str,
    pub code: i32,
    pub log: &'a str,
    pub log_path: &'a str,
    pub seconds: f64,
}

fn test_block(test: &Failed) -> Vec<String> {
    let mut out = vec![test.name.clone()];
    let lines = &test.output;
    let indent = |l: &String| format!("  {l}");
    if lines.len() <= TEST_LINES {
        out.extend(lines.iter().map(indent));
        return out;
    }
    // The panic message is at the head; the end often explains it.
    out.extend(lines[..TEST_LINES / 2].iter().map(indent));
    out.push(format!("  cut: {} lines", lines.len() - TEST_LINES));
    out.extend(lines[lines.len() - TEST_LINES / 2..].iter().map(indent));
    out
}

/// Errors and failed tests, within the byte budget.
fn failures(diagnostics: &Diagnostics, tests: &Tests) -> Vec<String> {
    let errors = diagnostics.errors.iter().take(MAX_ERRORS).cloned();
    let blocks = tests
        .failed
        .iter()
        .take(MAX_TESTS)
        .map(|t| test_block(t).join("\n"));
    let total = diagnostics.errors.len() + tests.failed.len();
    let mut out = Vec::new();
    let mut used = 0;
    for entry in errors.chain(blocks) {
        if used + entry.len() > MAX_BYTES && !out.is_empty() {
            break;
        }
        used += entry.len();
        out.push(entry);
    }
    let shown = out.len();
    if shown < total {
        let names: Vec<&str> = tests
            .failed
            .iter()
            .skip(shown.saturating_sub(diagnostics.errors.len().min(MAX_ERRORS)))
            .map(|t| t.name.as_str())
            .take(MAX_TESTS)
            .collect();
        out.push(format!(
            "cut: {} more failures {}",
            total - shown,
            names.join(", ")
        ));
    }
    out
}

/// The whole log when short, otherwise lines naming a problem plus the tail.
fn generic_failure(log: &str) -> Vec<String> {
    let lines: Vec<&str> = log.lines().collect();
    if lines.len() <= WHOLE {
        return lines.iter().map(|l| (*l).to_string()).collect();
    }
    let tail = lines.len() - TAIL;
    let problem = |l: &str| {
        ["error", "Error", "FAIL", "failed", "panicked"]
            .iter()
            .any(|w| l.contains(w))
    };
    let mut out: Vec<String> = lines[..tail]
        .iter()
        .enumerate()
        .filter(|(_, l)| problem(l))
        .map(|(at, l)| format!("{}: {l}", at + 1))
        .take(TAIL)
        .collect();
    out.push(format!("cut: {} lines; last {TAIL}:", tail - out.len()));
    out.extend(lines[tail..].iter().map(|l| (*l).to_string()));
    out
}

/// At most `max` printed lines; entries may hold several. The note names the full log.
fn cap_lines(body: Vec<String>, max: usize, log_path: &str) -> Vec<String> {
    let lines: Vec<String> = body
        .iter()
        .flat_map(|entry| entry.lines().map(str::to_string))
        .collect();
    if lines.len() <= max {
        return body;
    }
    let mut out: Vec<String> = lines[..max].to_vec();
    out.push(format!(
        "cut: {} more lines; full output: {log_path}",
        lines.len() - max
    ));
    out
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

    fn failed(&self, mut body: Vec<String>, what: &str) -> String {
        if body.is_empty() {
            body = generic_failure(self.log);
        }
        let mut body = cap_lines(body, MAX_LINES, self.log_path);
        body.push(format!(
            "FAILED exit {}: {}{what} {}",
            self.code,
            self.command,
            self.tail_note()
        ));
        body.join("\n")
    }

    fn cargo(&self) -> String {
        let diagnostics = compiler::parse(self.log);
        let tests = if self.kind == Kind::Test {
            testlog::parse(self.log)
        } else {
            Tests::default()
        };
        let mut what = tests
            .summary
            .as_ref()
            .map_or_else(String::new, |s| format!(": {s}"));
        what.push_str(&warnings(diagnostics.warnings));
        if self.code == 0 {
            return self.success(&what);
        }
        self.failed(failures(&diagnostics, &tests), &what)
    }

    /// A diff is what was asked for, so it prints on success too.
    fn diff(&self) -> String {
        // `--exit-code` returns 1 when there are differences.
        if self.code > 1 {
            return self.failed(Vec::new(), "");
        }
        if self.log.is_empty() {
            return self.success(": no differences");
        }
        let (mut out, cut) = diff::compact(self.log).unwrap_or_else(|| {
            // `--stat`, `--name-only` and the like are already short.
            let lines: Vec<&str> = self.log.lines().collect();
            let shown = lines.len().min(100);
            let out = lines[..shown].iter().map(|l| (*l).to_string()).collect();
            (out, lines.len() - shown)
        });
        if cut > 0 {
            out.push(format!("cut: {cut} lines; full output: {}", self.log_path));
        }
        out.join("\n")
    }

    /// The text to print.
    pub fn report(&self) -> String {
        match self.kind {
            Kind::Build | Kind::Test => self.cargo(),
            Kind::Diff(_) => self.diff(),
            Kind::Git(_) => self.git(),
            Kind::Grep => self.grep(),
            Kind::Fmt | Kind::Other if self.code == 0 => {
                let lines = self.log.lines().count();
                self.success(&format!(", {lines} lines"))
            }
            Kind::Fmt | Kind::Other => self.failed(Vec::new(), ""),
        }
    }

    /// Status, log and show are what was asked for, so they print on success.
    fn git(&self) -> String {
        if self.code != 0 {
            return self.failed(Vec::new(), "");
        }
        if self.log.is_empty() {
            return self.success(": nothing to show");
        }
        wrap::bounded(self.log, self.log_path)
    }

    /// Exit 1 is "no match", not a failure.
    fn grep(&self) -> String {
        if self.code > 1 {
            return self.failed(Vec::new(), "");
        }
        if self.log.is_empty() {
            return self.success(": no matches");
        }
        wrap::grep_summary(self.log, self.log_path)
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
            log,
            log_path: "L",
            seconds: 0.0,
        }
        .report()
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
