//! Failed tests from nextest and libtest output, without the harness boilerplate.

#[derive(Debug, Default, PartialEq)]
pub struct Failed {
    pub name: String,
    pub output: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Tests {
    pub failed: Vec<Failed>,
    /// nextest's summary, or the sum of libtest's result lines.
    pub summary: Option<String>,
    pub omitted: usize,
}

const MAX_TESTS: usize = 10;
const OUTPUT_LINES: usize = 20;

const STATUSES: &[&str] = &[
    "FAIL",
    "SIGSEGV",
    "SIGABRT",
    "SIGKILL",
    "SIGTERM",
    "ABORT",
    "TIMEOUT",
    "LEAK-FAIL",
    "FAIL + LEAK",
];

/// `FAIL [ 0.004s] (2/4) crate test::name` as `FAIL crate test::name`.
fn failure_header(line: &str) -> Option<String> {
    let (status, rest) = line.trim_start().split_once(" [")?;
    let status = status.trim();
    let status = status
        .strip_prefix("TRY ")
        .and_then(|try_status| try_status.split_once(' '))
        .map_or(status, |(_, status)| status);
    if !STATUSES.contains(&status) {
        return None;
    }
    let rest = rest.split_once(']')?.1.trim_start();
    let name = match rest.split_once(") ") {
        Some((count, name)) if count.starts_with('(') => name,
        _ => rest,
    };
    Some(format!("{status} {name}"))
}

fn is_boilerplate(line: &str) -> bool {
    let line = line.trim();
    line.is_empty()
        || line == "failures:"
        || line.starts_with("running ")
        || line.starts_with("test result:")
        || (line.starts_with("test ") && line.ends_with(" ... FAILED"))
        || line.starts_with("note: run with `RUST_BACKTRACE")
}

/// A line of captured test output, or `None` for boilerplate.
fn clean(line: &str, name: &str) -> Option<String> {
    // Libtest repeats the failed test's name under `failures:`.
    let own_name = !line.trim().is_empty() && name.rsplit(' ').next() == Some(line.trim());
    if is_boilerplate(line) || own_name {
        return None;
    }
    // `thread 'x' (123) panicked at a.rs:1:2:` needs only the place.
    Some(match line.split_once(" panicked at ") {
        Some((thread, place)) if thread.starts_with("thread ") => format!("panicked at {place}"),
        _ => line.to_string(),
    })
}

/// Where the parser is: inside a failed test's output or not.
#[derive(Default)]
pub struct Parser {
    tests: Tests,
    current: Option<Failed>,
    passed: usize,
    failed: usize,
    ignored: usize,
    binary: String,
    output_cut: usize,
}

impl Parser {
    fn close(&mut self) {
        let Some(mut done) = self.current.take() else {
            return;
        };
        // nextest repeats each failure under its summary.
        if self.tests.failed.iter().any(|f| f.name == done.name) {
            return;
        }

        if self.tests.failed.len() == MAX_TESTS {
            self.tests.omitted += 1;
            return;
        }

        if self.output_cut != 0 {
            done.output
                .insert(OUTPUT_LINES / 2, format!("cut: {} lines", self.output_cut));
        }
        self.tests.failed.push(done);
    }

    fn open(&mut self, name: String) {
        self.close();
        self.output_cut = 0;
        self.current = Some(Failed {
            name,
            output: Vec::new(),
        });
    }

    fn libtest_result(&mut self, line: &str) {
        let count = |word: &str| {
            line.split([';', '.'])
                .find_map(|part| part.trim().strip_suffix(word))
                .and_then(|n| n.trim().parse::<usize>().ok())
                .unwrap_or(0)
        };
        self.passed += count(" passed");
        self.failed += count(" failed");
        self.ignored += count(" ignored");
    }

    pub fn line(&mut self, line: &str) {
        let libtest_name = line
            .strip_prefix("---- ")
            .and_then(|l| l.strip_suffix(" stdout ----"));
        if let Some(name) = libtest_name {
            let binary = &self.binary;
            self.open(if binary.is_empty() {
                format!("FAIL {name}")
            } else {
                format!("FAIL {binary} {name}")
            });
        } else if let Some(binary) = binary(line) {
            self.close();
            self.binary = binary.to_owned();
        } else if let Some((name, detail)) = line
            .strip_prefix("journey-boot: ")
            .and_then(|line| line.split_once(" FAILED:"))
        {
            self.open(format!("FAIL {name}"));
            if let Some(current) = &mut self.current {
                current.output.push(detail.trim().to_owned());
            }
        } else if let Some(name) = failure_header(line) {
            self.open(name);
        } else if let Some((_, summary)) = line.split_once("Summary [") {
            self.close();
            self.tests.summary = summary.split_once("] ").map(|s| s.1.to_string());
        } else if ends_block(line) {
            self.close();
            if let Some(result) = line.strip_prefix("test result: ") {
                self.libtest_result(result);
            }
        } else if let Some(current) = &mut self.current {
            let nextest_section = line.starts_with("  stdout ") || line.starts_with("  stderr ");
            let text = line.strip_prefix("    ").unwrap_or(line);
            if !nextest_section && let Some(text) = clean(text, &current.name) {
                current.output.push(text);
                if current.output.len() > OUTPUT_LINES {
                    current.output.remove(OUTPUT_LINES / 2);
                    self.output_cut += 1;
                }
            }
        }
    }

    pub fn finish(mut self) -> Tests {
        self.close();
        if self.tests.summary.is_none() && self.passed + self.failed + self.ignored > 0 {
            self.tests.summary = Some(format!(
                "{} passed, {} failed, {} ignored",
                self.passed, self.failed, self.ignored
            ));
        }
        self.tests
    }
}

fn binary(line: &str) -> Option<&str> {
    let line = line.trim_start();
    if let Some(name) = line.strip_prefix("Doc-tests ") {
        return Some(name);
    }

    let (_, executable) = line.strip_prefix("Running ")?.rsplit_once(" (")?;
    executable.strip_suffix(')')
}

/// Lines that are never part of a test's output.
fn ends_block(line: &str) -> bool {
    let trimmed = line.trim_start();
    // nextest indents captured output by four spaces; its own lines differ.
    line.starts_with("────")
        || line == "failures:"
        || line.starts_with("test result: ")
        || line.starts_with("error: ")
        || line.starts_with("  Cancelling ")
        || (line.starts_with("        PASS [") && trimmed.starts_with("PASS"))
}

#[cfg(test)]
fn parse(log: &str) -> Tests {
    let mut parser = Parser::default();
    for line in log.lines() {
        parser.line(line);
    }
    parser.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEXTEST: &str = "    Starting 2 tests across 1 binary
        PASS [   0.004s] (1/2) fx tests::good
        FAIL [   0.004s] (2/2) fx tests::bad
  stdout ───

    running 1 test
    some stdout
    test tests::bad ... FAILED

    failures:

    failures:
        tests::bad

    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out

  stderr ───

    thread 'tests::bad' (12) panicked at src/lib.rs:11:9:
    assertion `left == right` failed
      left: 2
    note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

────────────
     Summary [   0.005s] 2 tests run: 1 passed, 1 failed, 0 skipped
        FAIL [   0.004s] (2/2) fx tests::bad
error: test run failed
";

    #[test]
    fn nextest_failure_once_with_only_its_output() {
        let found = parse(NEXTEST);
        assert_eq!(
            found.failed,
            [Failed {
                name: "FAIL fx tests::bad".into(),
                output: vec![
                    "some stdout".into(),
                    "panicked at src/lib.rs:11:9:".into(),
                    "assertion `left == right` failed".into(),
                    "  left: 2".into(),
                ],
            }]
        );
        assert_eq!(
            found.summary.as_deref(),
            Some("2 tests run: 1 passed, 1 failed, 0 skipped")
        );
    }

    #[test]
    fn libtest_failures_and_summed_results() {
        let log = "running 2 tests\ntest a ... FAILED\n\nfailures:\n\n---- a stdout ----\nError: \"nope\"\n\n\nfailures:\n    a\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured\ntest result: ok. 2 passed; 0 failed; 1 ignored; 0 measured\n";
        let found = parse(log);
        assert_eq!(found.failed.len(), 1);
        assert_eq!(found.failed[0].output, ["Error: \"nope\""]);
        assert_eq!(
            found.summary.as_deref(),
            Some("3 passed, 1 failed, 1 ignored")
        );
    }

    #[test]
    fn sibling_binaries_and_wm_journey_have_distinct_failures() {
        let found = parse(concat!(
            "     Running tests/a.rs (target/debug/deps/a)\n---- same stdout ----\na detail\n",
            "     Running tests/b.rs (target/debug/deps/b)\n---- same stdout ----\nb detail\n",
            "journey-boot: lock-idle FAILED: no frame\n",
        ));
        assert_eq!(
            found
                .failed
                .iter()
                .map(|test| test.name.as_str())
                .collect::<Vec<_>>(),
            [
                "FAIL target/debug/deps/a same",
                "FAIL target/debug/deps/b same",
                "FAIL lock-idle"
            ],
        );
        assert_eq!(found.failed[2].output, ["no frame"]);
    }
}
