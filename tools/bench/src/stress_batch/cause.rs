//! Why a run produced no data: classify the run's logs into one specific cause.

use std::fs;
use std::path::Path;

/// One line naming the likely cause of a failed run, from its console and harness logs.
pub fn classify(log: &str) -> String {
    let lower = log.to_lowercase();
    if lower.contains("oom-killed")
        || lower.contains("memory pressure")
        || lower.contains("out of memory")
    {
        return "OOM kill: the kernel killed processes during the run; use a smaller mix or more RAM".into();
    }
    if lower.contains("signal: 9") || lower.contains("sigkill") || lower.contains("killed") {
        return "killed by SIGKILL (usually the OOM killer)".into();
    }
    if lower.contains("could not compile")
        || lower.contains("error[e")
        || lower.contains("build failed")
    {
        let line = log
            .lines()
            .find(|l| l.starts_with("error"))
            .unwrap_or("compiler error");
        return format!("build error: {}", line.trim());
    }
    match log.lines().rev().find(|l| !l.trim().is_empty()) {
        Some(last) => format!("run failed: {}", last.trim()),
        None => "no log output: the run never started".into(),
    }
}

/// The cause for `run-NNN` in a batch directory, read from its logs.
pub fn of_run(dir: &Path) -> String {
    let text: String = ["console.log", "bench-stress.log"]
        .iter()
        .filter_map(|f| fs::read_to_string(dir.join(f)).ok())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return "no logs were kept; the run did not start".into();
    }
    classify(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_oom() {
        let log = "boom\nmemory pressure: the kernel OOM-killed 23 process(es) during the run";
        assert!(classify(log).starts_with("OOM kill"));
    }

    #[test]
    fn names_build_errors_and_falls_back_to_the_last_line() {
        assert_eq!(
            classify("x\nerror[E0432]: unresolved import\n"),
            "build error: error[E0432]: unresolved import"
        );
        assert_eq!(
            classify("a\n\nbench-stress failed after 3 s\n"),
            "run failed: bench-stress failed after 3 s"
        );
        assert!(classify("").contains("never started"));
    }
}
