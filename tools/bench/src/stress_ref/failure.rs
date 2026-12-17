//! Structured cause of a run that left no usable data, written to `manifest.json` as
//! `failure_kind`: `oom`, `build`, `no-metrics` or `timeout`.

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;

/// Console tail read for classification.
const TAIL_BYTES: usize = 64 * 1024;

/// The failure kind of a run, or `None` when it finished and captured metrics.
pub(super) fn kind(
    status: Option<ExitStatus>,
    error: Option<&str>,
    log: &str,
    captured: bool,
) -> Option<&'static str> {
    let failed = error.is_some() || !status.is_some_and(|s| s.success());
    if !failed {
        return (!captured).then_some("no-metrics");
    }
    let lower = log.to_lowercase();
    let signal = status.and_then(|s| s.signal());
    Some(
        if lower.contains("oom-killed")
            || lower.contains("memory pressure")
            || lower.contains("out of memory")
            || signal == Some(9)
        {
            "oom"
        } else if lower.contains("could not compile")
            || lower.contains("error[e")
            || lower.contains("build failed")
        {
            "build"
        } else if lower.contains("timed out")
            || lower.contains("timeout")
            || status.and_then(|s| s.code()) == Some(124)
            || signal == Some(15)
        {
            "timeout"
        } else {
            "no-metrics"
        },
    )
}

/// The last bytes of a run's console log (empty when unreadable).
pub(super) fn console_tail(path: &Path) -> String {
    let text = fs::read(path).unwrap_or_default();
    let from = text.len().saturating_sub(TAIL_BYTES);
    String::from_utf8_lossy(&text[from..]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exit(code: i32) -> Option<ExitStatus> {
        Some(ExitStatus::from_raw(code << 8))
    }

    #[test]
    fn classifies_by_log_then_signal() {
        let fail = exit(1);
        let of = |log| kind(fail, None, log, false);
        assert_eq!(of("the kernel OOM-killed 3 process(es)"), Some("oom"));
        assert_eq!(of("error[E0432]: unresolved import"), Some("build"));
        assert_eq!(of("run timed out after 600 s"), Some("timeout"));
        assert_eq!(of("something else"), Some("no-metrics"));
        assert_eq!(
            kind(Some(ExitStatus::from_raw(9)), None, "", false),
            Some("oom")
        );
        assert_eq!(kind(exit(124), None, "", false), Some("timeout"));
    }

    #[test]
    fn a_clean_run_fails_only_for_missing_captures() {
        assert_eq!(kind(exit(0), None, "", true), None);
        assert_eq!(kind(exit(0), None, "", false), Some("no-metrics"));
        assert_eq!(
            kind(exit(0), Some("source moved"), "", true),
            Some("no-metrics")
        );
    }
}
