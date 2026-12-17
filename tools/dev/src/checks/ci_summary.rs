//! Summarize measured commands; GitHub job status remains the verification result.

use super::step_summary;
use crate::common::json::Json;
use std::process::ExitCode;

const DEFAULT_PATH: &str = ".target/logs/command-metrics.jsonl";
const NOTE: &str = "RSS is the largest reaped child process, not simultaneous aggregate memory. \
Nested phases overlap; neither wall nor child CPU times may be added. \
Queue time, complete job duration and aggregate runner minutes come from Actions job metadata. \
Test discovery, counts, skips and failures remain in the preserved command logs.";

fn number(row: &Json, key: &str) -> Result<f64, String> {
    match row.get(key) {
        Json::Null => Err(format!("command measurement lacks {key}")),
        value => value
            .as_f64()
            .filter(|number| number.is_finite() && *number >= 0.0)
            .ok_or_else(|| "invalid command resource measurement".to_string()),
    }
}

fn text(value: &Json) -> String {
    value.as_str().map_or_else(|| value.write(), str::to_string)
}

/// The Markdown report for the measurement rows in `rows` (one JSON object per line), or the
/// no-measurement notice when `rows` is `None`.
pub fn report(rows: Option<&str>) -> Result<String, String> {
    let mut lines = vec!["## Command costs".to_string(), String::new()];
    let Some(rows) = rows else {
        lines.push("No command measurements were recorded.".to_string());
        lines.push(String::new());

        return Ok(lines.join("\n"));
    };
    lines.push(
        "| Phase | Wall seconds | Child CPU seconds | Largest child RSS MiB | Exit |".to_string(),
    );
    lines.push("| --- | ---: | ---: | ---: | ---: |".to_string());

    for line in rows.lines().filter(|line| !line.trim().is_empty()) {
        let row = Json::parse(line)?;

        if row.get("schema_version").as_f64() != Some(1.0) {
            return Err("unsupported command measurement schema".to_string());
        }

        let wall = number(&row, "wall_seconds")?;
        let user = number(&row, "child_user_seconds")?;
        let system = number(&row, "child_system_seconds")?;
        let rss = number(&row, "child_peak_rss_kib")?;
        let phase = text(row.get("phase"))
            .replace('|', "\\|")
            .replace('\n', " ");
        let exit = match row.get("exit_code") {
            Json::Null => return Err("command measurement lacks exit_code".to_string()),
            code => text(code),
        };
        lines.push(format!(
            "| {phase} | {wall:.3} | {:.3} | {:.1} | {exit} |",
            user + system,
            rss / 1024.0
        ));
    }

    lines.extend([String::new(), NOTE.to_string(), String::new()]);

    Ok(lines.join("\n"))
}

pub fn run(args: &[String]) -> ExitCode {
    crate::common::finish(execute(args.first().map_or(DEFAULT_PATH, String::as_str)))
}

fn execute(path: &str) -> Result<(), String> {
    let rows = if std::path::Path::new(path).is_file() {
        let bytes = std::fs::read(path).map_err(|error| format!("{path}: {error}"))?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };
    let text = report(rows.as_deref())?;
    print!("{text}");
    step_summary::append(&text)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::report;

    const ROW: &str = r#"{"schema_version":1,"phase":"a|b","wall_seconds":1.5,"exit_code":-15,"child_user_seconds":0.25,"child_system_seconds":0.5,"child_peak_rss_kib":2048}"#;

    #[test]
    fn renders_rows_with_escaped_phase_and_cpu_sum() {
        let text = report(Some(&format!("{ROW}\n\n"))).unwrap();

        assert!(
            text.contains("| a\\|b | 1.500 | 0.750 | 2.0 | -15 |"),
            "{text}"
        );
        assert!(text.contains("not simultaneous aggregate memory"));
        assert!(text.ends_with("command logs.\n"));
    }

    #[test]
    fn missing_file_is_reported_and_bad_rows_fail() {
        assert!(
            report(None)
                .unwrap()
                .ends_with("No command measurements were recorded.\n")
        );
        assert!(
            report(Some(
                &ROW.replace("\"schema_version\":1", "\"schema_version\":2")
            ))
            .is_err()
        );
        assert!(report(Some(&ROW.replace("0.25", "-1"))).is_err());
    }
}
