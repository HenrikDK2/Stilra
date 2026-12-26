//! Short gate summary: one line per stage on stdout, failure excerpts in a log.
//!
//! Each stage row ends with its log path. One trailing line names what failed in every failed
//! stage.

use super::gate_full::REDUCED_MARK;
use regex_lite::Regex;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const WIDTH: usize = 120;

pub struct Stage {
    pub code: i32,
    pub seconds: f64,
    pub log: Option<PathBuf>,
    pub note: String,
}

fn is_failure(line: &str) -> bool {
    static FAILURE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = FAILURE
        .get_or_init(|| Regex::new(r"(?i)\b(?:FAIL|FAILED|error|panicked|SIGABRT|TIMEOUT)\b").ok());

    re.as_ref().is_some_and(|re| re.is_match(line))
}

fn log_lines(log: &Path) -> Vec<String> {
    let text = std::fs::read(log).map(|b| String::from_utf8_lossy(&b).into_owned());

    text.unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn clip(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

fn excerpt(log: &Path) -> Vec<String> {
    let limit = 12;
    let lines = log_lines(log);

    if lines.len() <= limit {
        return lines;
    }

    let hits: Vec<String> = lines
        .iter()
        .filter(|l| is_failure(l))
        .map(|l| clip(l.trim_end(), 160))
        .collect();
    let chosen = if hits.is_empty() { &lines } else { &hits };

    chosen[chosen.len().saturating_sub(limit)..].to_vec()
}

/// Count and names (`3: a, b, +1 more`), at most `width` characters when one name fits.
fn joined(names: &[String]) -> String {
    let mut unique: Vec<&String> = Vec::new();

    for name in names {
        // perf-ok: small bounded list; a set would cost more
        if !unique.contains(&name) {
            unique.push(name);
        }
    }

    for count in (1..=unique.len()).rev() {
        let more = if count < unique.len() {
            format!(", +{} more", unique.len() - count)
        } else {
            String::new()
        };
        let list: Vec<&str> = unique[..count].iter().map(|s| s.as_str()).collect();
        let text = format!("{}: {}{more}", unique.len(), list.join(", "));

        if text.chars().count() <= WIDTH {
            return text;
        }
    }

    format!("{}: +{} more", unique.len(), unique.len())
}

fn failed(name: &str, log: &Path) -> String {
    let lines = log_lines(log);
    let run = Regex::new(r"^journey-boot: (\S+) FAILED\b");
    let test = Regex::new(r"^test (\S+) \.\.\. FAILED");
    let lint = Regex::new(r"^lint: \d+ rules? failed: (.*)");
    let capture = |re: &Result<Regex, _>| -> Vec<String> {
        re.as_ref().map_or(Vec::new(), |re| {
            lines
                .iter()
                .filter_map(|l| Some(re.captures(l)?.get(1)?.as_str().to_string()))
                .collect()
        })
    };

    let runs = capture(&run);
    let tests = capture(&test);
    let rules = capture(&lint);

    if !runs.is_empty() {
        return format!("{name} {}", joined(&runs));
    }

    if !tests.is_empty() {
        return format!("{name} {}", joined(&tests));
    }

    if let Some(last) = rules.last() {
        let names: Vec<String> = last.split(", ").map(str::to_string).collect();

        return format!("{name} {}", joined(&names));
    }

    let hits: Vec<&String> = lines.iter().filter(|l| is_failure(l)).collect();
    let last = hits
        .last()
        .map(|l| l.trim().to_string())
        .or_else(|| lines.last().cloned())
        .unwrap_or_else(|| "no output".to_string());

    format!("{name} {}", clip(&last, WIDTH))
}

/// (stdout lines, detail lines).
pub fn render(
    verdict: &str,
    scope: &str,
    seconds: f64,
    skipped: &[&str],
    results: &[(String, Stage)],
    details: &Path,
) -> (Vec<String>, Vec<String>) {
    let skip = if skipped.is_empty() {
        String::new()
    } else {
        format!("; no {}", skipped.join(", "))
    };
    let mut lines = vec![format!("gate {verdict} ({scope}): {seconds:.1} s{skip}")];
    let (mut detail, mut failures, mut tails) = (Vec::new(), Vec::new(), Vec::new());

    for (name, stage) in results {
        let reduced = stage.note.starts_with(REDUCED_MARK);

        let state = if reduced {
            "REDUCED".to_string()
        } else if !stage.note.is_empty() {
            stage.note.split(' ').next().unwrap_or("").to_string()
        } else if stage.code == 0 {
            "ok".to_string()
        } else {
            format!("FAILED exit {}", stage.code)
        };
        let log = stage
            .log
            .as_ref()
            .map_or_else(|| stage.note.clone(), |log| log.display().to_string());

        if reduced {
            tails.push(format!("  {}", stage.note));
        }

        lines.push(format!(
            "  {name:8} {state:14} {:7.1} s  {log}",
            stage.seconds
        ));

        if stage.code != 0 {
            if let Some(log) = &stage.log {
                failures.push(failed(name, log));
                detail.push(format!("{name}: {}", log.display()));
                detail.extend(excerpt(log).iter().map(|l| format!("    {l}")));
            } else {
                failures.push(format!("{name} {}", stage.note));
                detail.push(format!("{name}: {}", stage.note));
            }
        }
    }

    if !failures.is_empty() {
        lines.push(format!(
            "  failed: {}; excerpts {}",
            failures.join("; "),
            details.display()
        ));
    }

    lines.extend(tails);

    (lines, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_tool_common::testing::TempDir;

    #[test]
    fn failures_are_named_in_one_line() {
        let dir = TempDir::new("stilra-dev-summary");
        let journey = dir.write(
            "j.log",
            "journey-boot: lock-idle FAILED x\njourney-boot: other FAILED\n",
        );
        let tests = dir.write("t.log", "test a::b ... FAILED\n");
        let failed = |seconds, log| Stage {
            code: 1,
            seconds,
            log: Some(log),
            note: String::new(),
        };

        let rows = vec![
            ("tests".to_string(), failed(367.5, tests)),
            ("journey".to_string(), failed(9.04, journey)),
        ];
        let (lines, detail) = render(
            "FAILED",
            "full",
            1613.3,
            &["lint"],
            &rows,
            Path::new("d.log"),
        );

        assert_eq!(lines[0], "gate FAILED (full): 1613.3 s; no lint");
        assert!(lines[1].starts_with("  tests    FAILED exit 1    367.5 s  "));
        assert_eq!(
            lines[3],
            "  failed: tests 1: a::b; journey 2: lock-idle, other; excerpts d.log"
        );
        assert_eq!(detail.len(), 5);
    }

    #[test]
    fn reduced_vm_test_is_named_in_the_tail() {
        let reduced = Stage {
            code: 0,
            seconds: 100.0,
            log: Some(PathBuf::from("vm.log")),
            note: "vm-test REDUCED (no /dev/kvm): only the boot proof ran".into(),
        };

        let rows = vec![("vm-test".to_string(), reduced)];
        let (lines, _) = render("ok", "full", 1.0, &[], &rows, Path::new("d.log"));

        assert!(lines[1].contains("REDUCED"), "{lines:?}");
        assert_eq!(
            lines.last().map(String::as_str),
            Some("  vm-test REDUCED (no /dev/kvm): only the boot proof ran")
        );
    }
}
