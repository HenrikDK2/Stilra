//! A short check before a batch spends its budget: the build works with test-switches, the
//! profiler writes `opt_switches` counters and one quick run yields CPU, lag and PSS data.

use super::cause;
use crate::stress_compare::first_capture;
use std::fs;
use std::path::Path;

/// What the check run left behind.
#[derive(Default)]
pub struct Findings {
    /// The run exited with success.
    pub finished: bool,
    /// Its console and harness logs.
    pub log: String,
    /// `profiler.json` listed `opt_switches` sites.
    pub counters: bool,
    pub metrics: Metrics,
}

/// Which metrics the run captured.
#[derive(Default, Clone, Copy)]
pub struct Metrics {
    pub cpu: bool,
    pub lag: bool,
    pub pss: bool,
}

/// `Ok` when a batch can proceed; otherwise the single specific reason it cannot.
pub fn verdict(findings: &Findings) -> Result<(), String> {
    if !findings.finished {
        let cause = cause::classify(&findings.log);
        let kind = if cause.starts_with("OOM") || cause.starts_with("killed") {
            "OOM"
        } else if cause.starts_with("build error") {
            "build error"
        } else {
            "run failed"
        };
        return Err(format!("preflight failed ({kind}): {cause}"));
    }
    if !findings.counters {
        return Err("preflight failed (no counters): profiler.json has no opt_switches; the build lacks `stilra-sys/test-switches`".into());
    }
    let missing: Vec<&str> = [
        (findings.metrics.cpu, "CPU"),
        (findings.metrics.lag, "input lag"),
        (findings.metrics.pss, "PSS"),
    ]
    .iter()
    .filter(|(ok, _)| !ok)
    .map(|(_, name)| *name)
    .collect();
    if !missing.is_empty() {
        return Err(format!(
            "preflight failed (no metrics): the run finished without {} data",
            missing.join(", ")
        ));
    }
    Ok(())
}

/// One line after the all-on preflight run: the switches that never entered (not exercised by
/// this workload, so a batch could not judge them).
pub fn zero_hits(run: &Path, names: &[String]) -> String {
    let Ok(Some((path, _))) = first_capture(run) else {
        return "stress-batch: preflight left no capture; switch hits unknown".into();
    };
    let (source, tallies) = super::hits::read(&path);
    if source != super::hits::Source::Counted {
        return format!("stress-batch: preflight capture has no switch counters ({source:?})");
    }
    let zero: Vec<&str> = names
        .iter()
        .filter(|n| tallies.get(*n).is_none_or(|t| t.on + t.off == 0.0))
        .map(String::as_str)
        .collect();
    if zero.is_empty() {
        "stress-batch: preflight all-on run: every switch was hit".into()
    } else {
        format!(
            "stress-batch: preflight all-on run: zero-hit switches (not exercised by this workload): {}",
            zero.join(", ")
        )
    }
}

/// Read the quick run's directory into findings.
pub fn inspect(run: &Path, finished: bool) -> Findings {
    let log: Vec<String> = ["console.log", "bench-stress.log"]
        .iter()
        .filter_map(|f| fs::read_to_string(run.join(f)).ok())
        .collect();
    let mut found = Findings {
        finished,
        log: log.join("\n"),
        ..Findings::default()
    };
    if let Ok(Some((path, data))) = first_capture(run) {
        found.counters = super::batch::hits(&path, &[]).0;
        let has = |p, k| super::metrics::value(&data, p, k).is_some();
        found.metrics = Metrics {
            cpu: has("wm+panel", "cpu_s"),
            lag: has("wm", "lag_p95_ms"),
            pss: has("wm", "pss_mib"),
        };
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Findings {
        Findings {
            finished: true,
            counters: true,
            metrics: Metrics {
                cpu: true,
                lag: true,
                pss: true,
            },
            ..Findings::default()
        }
    }

    #[test]
    fn passes_when_everything_is_present() {
        assert!(verdict(&good()).is_ok());
    }

    #[test]
    fn names_the_first_specific_failure() {
        let oom = Findings {
            finished: false,
            log: "the kernel OOM-killed 3 process(es)".into(),
            ..good()
        };
        assert!(verdict(&oom).unwrap_err().contains("(OOM)"));
        let build = Findings {
            finished: false,
            log: "error[E0425]: nope".into(),
            ..good()
        };
        assert!(verdict(&build).unwrap_err().contains("(build error)"));
        let counters = Findings {
            counters: false,
            ..good()
        };
        assert!(verdict(&counters).unwrap_err().contains("(no counters)"));
        let metrics = Findings {
            metrics: Metrics {
                lag: false,
                pss: false,
                ..good().metrics
            },
            ..good()
        };
        let message = verdict(&metrics).unwrap_err();
        assert!(
            message.contains("(no metrics)") && message.contains("input lag, PSS"),
            "{message}"
        );
    }
}
