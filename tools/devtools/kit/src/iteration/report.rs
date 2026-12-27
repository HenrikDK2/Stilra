//! One report per successful run. Retain the warm-up and all samples separately.
use crate::sayln;
use std::path::Path;
use std::process::Command;

pub struct Report(String);

impl Report {
    pub fn new(root: &Path, args: &[String]) -> Result<Self, String> {
        let mut report = Self(String::new());
        report.note("arguments", &format!("{args:?}"));
        for (name, program, args) in [
            ("commit", "git", &["rev-parse", "HEAD"][..]),
            ("changes", "git", &["status", "--porcelain"][..]),
            ("rustc", "rustc", &["--version"][..]),
            ("cargo", "cargo", &["--version"][..]),
        ] {
            let output = Command::new(program)
                .args(args)
                .current_dir(root)
                .output()
                .map_err(|e| format!("{program}: {e}"))?;
            if !output.status.success() {
                return Err(format!(
                    "{program}: {}",
                    String::from_utf8_lossy(&output.stderr)
                ));
            }

            let text = String::from_utf8_lossy(&output.stdout);
            if name == "changes" {
                report.note(name, if text.is_empty() { "clean" } else { "dirty" });
            } else {
                report.note(name, text.trim());
            }
        }

        let cpu = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let model = cpu
            .lines()
            .find(|line| line.starts_with("model name"))
            .and_then(|line| line.split_once(':'))
            .map_or("unknown", |(_, s)| s.trim());
        report.note("cpu", model);
        report.note(
            "parallelism",
            &std::thread::available_parallelism()
                .map_err(|e| e.to_string())?
                .to_string(),
        );
        report.note(
            "load",
            std::fs::read_to_string("/proc/loadavg")
                .unwrap_or_default()
                .trim(),
        );
        for key in [
            "CARGO_INCREMENTAL",
            "CARGO_BUILD_JOBS",
            "CARGO_RESOLVER_FEATURE_UNIFICATION",
            "RUSTC_WRAPPER",
        ] {
            if let Ok(value) = std::env::var(key) {
                report.note(key, &value);
            }
        }

        sayln!(report.0, "step\twarm-up s\tmedian s\tmin s\tmax s\truns s");
        Ok(report)
    }

    pub fn note(&mut self, key: &str, value: &str) {
        sayln!(self.0, "# {key}\t{}", value.escape_default());
    }

    pub fn row(&mut self, label: &str, warm: Option<f64>, runs: &[f64]) {
        let mut sorted = runs.to_vec();
        sorted.sort_by(f64::total_cmp);
        let last = sorted.len() - 1;
        let median = (sorted[last / 2] + sorted[sorted.len() / 2]) / 2.;
        let first = warm.map_or_else(|| "-".into(), |s| format!("{s:.4}"));
        sayln!(
            self.0,
            "{label}\t{first}\t{median:.4}\t{:.4}\t{:.4}\t{runs:?}",
            sorted[0],
            sorted[last]
        );
    }

    pub fn finish(self, root: &Path, out: &mut String) -> Result<(), String> {
        let path = root.join("target/iteration/latest.tsv");
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &self.0)
            .and_then(|()| std::fs::rename(tmp, &path))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        sayln!(out, "{}report: {}", self.0, path.display());
        Ok(())
    }
}
