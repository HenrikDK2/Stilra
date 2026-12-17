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

/// Seconds a command took, or the last stderr lines when it failed. Output is discarded.
pub fn time_command(command: &mut Command, stdin: Option<&str>) -> Result<f64, String> {
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    command.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let start = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("spawn failed: {e}"))?;

    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = std::io::Write::write_all(&mut pipe, text.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("wait failed: {e}"))?;
    let seconds = start.elapsed().as_secs_f64();

    // Hooks may exit 2 to deny; only a missing process or signal is a failure here.
    if output.status.code().is_none() {
        return Err(tail(&output.stderr));
    }

    Ok(seconds)
}

/// Like `time_command`, but a non-zero exit is a failure too.
pub fn time_ok(command: &mut Command) -> Result<f64, String> {
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    command.stdin(Stdio::null());
    let start = Instant::now();
    let output = command.output().map_err(|e| format!("spawn failed: {e}"))?;
    let seconds = start.elapsed().as_secs_f64();

    if output.status.success() {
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
