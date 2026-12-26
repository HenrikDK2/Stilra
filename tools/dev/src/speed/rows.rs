//! Result rows of the speed harness: timing helpers, the printed table and the TSV file.

use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

/// One measurement: metric name, seconds and a free-text note.
pub struct Row {
    pub metric: String,
    pub seconds: f64,
    pub note: String,
}

impl Row {
    pub fn new(metric: impl Into<String>, seconds: f64, note: impl Into<String>) -> Row {
        Row {
            metric: metric.into(),
            seconds,
            note: note.into(),
        }
    }

    /// A metric that could not be measured; its seconds read `-1`.
    pub fn failed(metric: impl Into<String>, note: impl Into<String>) -> Row {
        Row::new(metric, -1.0, note)
    }
}

/// The median of `values` (mean of the middle pair when even); 0 when empty.
pub fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;

    match values.len() {
        0 => 0.0,
        n if n % 2 == 1 => values[middle],
        _ => f64::midpoint(values[middle - 1], values[middle]),
    }
}

/// Measure the launcher usage path, which exits with status 2.
pub fn time_usage(command: &mut Command) -> Result<f64, String> {
    time_status(command, 2)
}

pub fn time_ok(command: &mut Command) -> Result<f64, String> {
    time_status(command, 0)
}

fn time_status(command: &mut Command, expected: i32) -> Result<f64, String> {
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    command.stdin(Stdio::null());
    let start = Instant::now();
    let output = command.output().map_err(|e| format!("spawn failed: {e}"))?;
    let seconds = start.elapsed().as_secs_f64();

    if output.status.code() == Some(expected) {
        Ok(seconds)
    } else {
        Err(format!(
            "exit {}: {}",
            output.status.code().unwrap_or(-1),
            tail(&output.stderr)
        ))
    }
}

fn tail(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().collect();

    lines[lines.len().saturating_sub(3)..].join(" | ")
}

/// The aligned table printed at the end of a run.
pub fn table(rows: &[Row]) -> String {
    let width = rows
        .iter()
        .map(|r| r.metric.len())
        .max()
        .unwrap_or(6)
        .max(6);
    let mut out = format!("{:<width$}  {:>9}  note\n", "metric", "seconds");

    for row in rows {
        let _ = writeln!(
            out,
            "{:<width$}  {:>9.3}  {}",
            row.metric, row.seconds, row.note
        );
    }

    out
}

/// The TSV file body: header, then one line per row with tabs and newlines in notes folded.
pub fn tsv(rows: &[Row]) -> String {
    let mut out = String::from("metric\tseconds\tnote\n");

    for row in rows {
        let note = row.note.replace(['\t', '\n'], " ");
        let _ = writeln!(out, "{}\t{:.3}\t{note}", row.metric, row.seconds);
    }

    out
}

pub fn write_tsv(path: &Path, rows: &[Row]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    std::fs::write(path, tsv(rows)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_picks_the_middle() {
        assert!((median(&mut [3.0, 1.0, 2.0]) - 2.0).abs() < f64::EPSILON);
        assert!((median(&mut [4.0, 1.0, 2.0, 3.0]) - 2.5).abs() < f64::EPSILON);
        assert!(median(&mut []).abs() < f64::EPSILON);
    }

    #[test]
    fn tsv_folds_whitespace_in_notes() {
        let rows = [Row::new("a", 1.5, "x\ty\nz")];

        assert_eq!(tsv(&rows), "metric\tseconds\tnote\na\t1.500\tx y z\n");
    }
}
