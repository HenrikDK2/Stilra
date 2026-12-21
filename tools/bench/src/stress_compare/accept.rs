//! The owner's acceptance of a stress comparison, and what stands against it.

use super::judge::{Evidence, Judged};

const MIN_GAIN: f64 = 2.0;
/// Whole-run compositor cost of one frame. Total CPU barely moves when the compositor fills its
/// core, because slower frames only get fewer: 1.5 ms more per frame raised the median compose
/// time by 29% and CPU seconds by under 4%.
const PER_FRAME: &[&str] = &["compose_p50_ms", "cpu_ms_per_frame"];

/// Collects the evidence for one verdict while the table is written.
pub struct Acceptance {
    confirm: bool,
    panel: bool,
    /// The gain that is asked for: process, delta in percent, whether it is proven.
    primary: Vec<(String, f64, bool)>,
    vetoes: Vec<String>,
    doubts: Vec<String>,
    resolution: Vec<String>,
}

impl Acceptance {
    pub fn new(confirm: bool, panel: bool) -> Self {
        Self {
            confirm,
            panel,
            primary: Vec::new(),
            vetoes: Vec::new(),
            doubts: Vec::new(),
            resolution: Vec::new(),
        }
    }

    fn asked(&self, process: &str, metric: &str) -> bool {
        if self.confirm {
            metric == "cpu_ms_per_frame" && (process == "wm" || process == "panel" && self.panel)
        } else {
            metric == "cpu_s" && process == "wm+panel"
        }
    }

    pub fn add(&mut self, (process, phase, metric): (&str, &str, &str), label: &str, j: &Judged) {
        let whole = phase == "all";
        let asked = whole && self.asked(process, metric);
        let guard = matches!(metric, "lag_p95_ms" | "pss_mib");
        let per_frame = whole && process == "wm" && PER_FRAME.contains(&metric);
        let change = format!("{process} {phase} {label} {:+.1}%", j.delta);
        if asked {
            let proven = j.better(Evidence::Likely);
            self.primary.push((process.to_owned(), j.delta, proven));
        }
        if guard && j.worse(Evidence::Sure) {
            self.vetoes.push(change);
        } else if guard && j.worse(Evidence::Likely) {
            self.doubts.push(format!("likely regression: {change}"));
        } else if guard && j.worse(Evidence::Unclear) {
            self.doubts
                .push(format!("regression not ruled out: {change}"));
        } else if per_frame && j.worse(Evidence::Likely) {
            self.doubts.push(format!("frames cost more: {change}"));
        }
        if asked || per_frame || guard && whole && process == "wm" {
            self.resolution
                .push(format!("{process} {label} {:.1}%", j.resolution));
        }
    }

    /// The closing lines, and whether the evidence was complete.
    pub fn conclude(self, gaps: &[String]) -> (Vec<String>, bool) {
        let mut lines = vec![format!(
            "smallest change these runs can show: {}",
            self.resolution.join(", ")
        )];
        lines.extend(gaps.iter().map(|gap| format!("missing: {gap}")));
        let expected = 1 + usize::from(self.confirm && self.panel);
        let complete = self.primary.len() == expected && gaps.is_empty();
        let what = if self.confirm { "CPU/frame" } else { "CPU s" };
        for (process, delta, proven) in &self.primary {
            let text = match (*delta <= -MIN_GAIN, *proven) {
                (true, true) => "gain >= 2%",
                (true, false) => "gain not proven",
                (false, _) => "below the 2% gain bar",
            };
            lines.push(format!("primary {process} {what} {delta:+.1}%: {text}"));
        }
        lines.extend(self.vetoes.iter().map(|v| format!("veto: {v}")));
        lines.extend(self.doubts.iter().cloned());
        let below = self.primary.iter().any(|(_, delta, _)| *delta > -MIN_GAIN);
        let proven = self.primary.iter().all(|(.., proven)| *proven);
        lines.push(format!(
            "acceptance: {}",
            if !complete {
                "unknown (evidence missing)"
            } else if below || !self.vetoes.is_empty() {
                "REJECT"
            } else if !proven || !self.doubts.is_empty() {
                "INCONCLUSIVE (add runs to both sides; explain a cost that stays)"
            } else {
                "ACCEPT"
            }
        ));
        (lines, complete)
    }
}
