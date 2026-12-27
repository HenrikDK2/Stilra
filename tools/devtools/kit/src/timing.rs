//! Test times from nextest status lines.

use std::collections::BTreeMap;

/// Environment that makes nextest print a timed line for every test.
pub const NEXTEST_ENV: [(&str, &str); 2] = [
    ("NEXTEST_STATUS_LEVEL", "pass"),
    ("NEXTEST_HIDE_PROGRESS_BAR", "1"),
];

/// `PASS [   0.004s] (1/2) fx tests::good` as `("PASS", "fx tests::good", 0.004)`.
fn line(line: &str) -> Option<(&str, &str, f64)> {
    let (status, rest) = line.trim_start().split_once(" [")?;
    let status = status.split_whitespace().last()?;
    if status.is_empty() || !status.bytes().all(|b| b.is_ascii_uppercase() || b == b'-') {
        return None;
    }
    let (time, rest) = rest.split_once(']')?;
    let seconds = time.trim().strip_suffix('s')?.parse::<f64>().ok()?;
    let rest = rest.trim_start();
    let name = match rest.split_once(") ") {
        Some((count, name)) if count.starts_with('(') => name,
        _ => rest,
    };
    Some((status, name.trim_end(), seconds))
}

/// Adds every timed test in `log` to `times`, keeping each test's longest time.
pub fn record(times: &mut BTreeMap<String, f64>, log: &str) {
    for (_, name, seconds) in log.lines().filter_map(line) {
        if !seconds.is_finite() || seconds < 0.0 {
            continue;
        }

        let slot = times.entry(name.to_string()).or_insert(seconds);
        *slot = slot.max(seconds);
    }
}

/// One timed PASS per test in a successful nextest run.
pub fn completed(log: &str) -> Result<BTreeMap<String, f64>, String> {
    let mut found = BTreeMap::new();
    let mut expected = None;
    for text in log.lines().map(str::trim_start) {
        if let Some(summary) = text.strip_prefix("Summary [") {
            expected = summary
                .split_once(']')
                .and_then(|(_, tail)| tail.split_whitespace().next()?.parse::<usize>().ok());
        } else if let Some(("PASS" | "LEAK", name, seconds)) = line(text)
            && (!seconds.is_finite()
                || seconds < 0.0
                || found.insert(name.to_owned(), seconds).is_some())
        {
            return Err(format!("invalid or duplicate timing for {name}: {seconds}"));
        }
    }

    let expected = expected.ok_or("nextest timing summary missing or malformed")?;
    if found.len() != expected {
        return Err(format!(
            "nextest ran {expected} tests but recorded {} timings",
            found.len()
        ));
    }
    Ok(found)
}

/// What nextest printed for each test that did not pass: its status line and output, at most
/// `count` lines of each.
pub fn failures(log: &str, count: usize) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut failed = false;
    for text in log.lines() {
        if text.starts_with("────") {
            break;
        }
        if let Some((status, ..)) = line(text) {
            failed = !matches!(status, "PASS" | "LEAK");
            if failed {
                blocks.push(String::new());
            }
        }
        if failed && let Some(block) = blocks.last_mut() {
            block.push_str(text);
            block.push('\n');
        }
    }
    blocks
        .iter()
        .map(|block| crate::spawn::tail(block, count))
        .collect()
}

/// Tests slowest first; ties by name.
pub fn ranked(times: &BTreeMap<String, f64>) -> Vec<(&str, f64)> {
    let mut all: Vec<(&str, f64)> = times.iter().map(|(n, s)| (n.as_str(), *s)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    all
}

/// One line per test: `  1.234 s  name`.
pub fn show(tests: &[(&str, f64)]) -> String {
    let mut out = String::new();
    for (name, seconds) in tests {
        crate::sayln!(out, "  {seconds:6.3} s  {name}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn successful_status_does_not_make_partial_or_nonfinite_timings_complete() {
        let summary = "Summary [0.2s] 2 tests run: 2 passed\n";
        let a = "PASS [0.1s] pkg::journeys first\n";
        let b = "PASS [0.0s] pkg::journeys second\n";
        assert_eq!(completed(&format!("{a}{b}{summary}")).unwrap().len(), 2);
        for bad in ["", "PASS [NaNs] pkg::journeys second\n", a] {
            assert!(completed(&format!("{a}{bad}{summary}")).is_err());
        }
    }

    const LOG: &str = "    Starting 3 tests across 1 binary
        PASS [   0.004s] (1/3) fx tests::good
        FAIL [   1.250s] (2/3) fx tests::bad
        SLOW [> 60.000s] fx tests::stuck
  TRY 2 PASS [   0.900s] (3/3) fx tests::flaky
     Summary [   2.005s] 3 tests run: 2 passed, 1 failed, 0 skipped
        FAIL [   1.250s] (2/3) fx tests::bad
";

    #[test]
    fn reads_timed_status_lines_only() {
        let mut times = BTreeMap::new();
        record(&mut times, LOG);
        assert_eq!(
            ranked(&times),
            [
                ("fx tests::bad", 1.25),
                ("fx tests::flaky", 0.9),
                ("fx tests::good", 0.004)
            ]
        );
    }

    #[test]
    fn a_failure_comes_with_its_own_output_only() {
        let log = "        PASS [   0.004s] (1/3) fx tests::good
        FAIL [   1.250s] (2/3) fx tests::bad
  stderr ───
    line one
    panicked at bad.rs:3
        PASS [   0.004s] (3/3) fx tests::late
────────────
     Summary [   2.005s] 3 tests run: 2 passed, 1 failed, 0 skipped
        FAIL [   1.250s] (2/3) fx tests::bad
";
        assert_eq!(
            failures(log, 9),
            "        FAIL [   1.250s] (2/3) fx tests::bad\n  stderr ───\n    line one\n    panicked at bad.rs:3\n"
        );
        assert_eq!(
            failures(log, 1),
            "  ... 3 earlier lines in the log\n    panicked at bad.rs:3\n"
        );
        assert_eq!(failures("error: no such package\n", 9), "");
    }

    #[test]
    fn keeps_the_longest_of_several_runs() {
        let mut times = BTreeMap::new();
        record(&mut times, "PASS [   0.500s] a t\n");
        record(&mut times, "PASS [   0.300s] a t\nPASS [   0.300s] a u\n");
        assert_eq!(ranked(&times), [("a t", 0.5), ("a u", 0.3)]);
    }

    #[test]
    fn shows_seconds_then_name() {
        assert_eq!(show(&[("a t", 1.5)]), "   1.500 s  a t\n");
    }
}
