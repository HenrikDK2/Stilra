//! Warnings and errors of the latest session, grouped by category (the journey problem summary).
//!
//! Usage: `problems [--level LEVEL]`. Log directory: `$STILRA_LOG_DIR`, else
//! `$XDG_STATE_HOME/stilra/logs`, else `~/.local/state/stilra/logs`.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use stilra_tool_common::Result;
use stilra_tool_common::rx::re;

pub fn log_dir() -> Result<PathBuf> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());

    if let Some(explicit) = var("STILRA_LOG_DIR") {
        return Ok(PathBuf::from(explicit));
    }

    let state = match var("XDG_STATE_HOME") {
        Some(state) => state,
        None => format!(
            "{}/.local/state",
            std::env::var("HOME").map_err(|_| "HOME is not set")?
        ),
    };

    Ok(Path::new(&state).join("stilra/logs"))
}

fn head(row: &str) -> &str {
    row.split(" msg=").next().unwrap_or(row)
}

fn field(row: &str, name: &str) -> String {
    let pattern = format!(r#"(?:^| ){name}=("[^"]*"|\S*)"#);

    stilra_tool_common::rx::Regex::new(&pattern)
        .ok()
        .and_then(|regex| {
            regex
                .captures(head(row))
                .map(|found| found[1].trim_matches('"').to_string())
        })
        .unwrap_or_default()
}

/// Key of a row: wall time, then monotonic nanoseconds.
fn key(row: &str) -> (f64, u64) {
    let fields: Vec<(String, String)> = re(r#"(\w+)=("[^"]*"|\S*)"#)
        .captures_iter(head(row))
        .map(|found| (found[1].to_string(), found[2].to_string()))
        .collect();
    let get = |name: &str| {
        fields
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };

    (
        get("wall")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.0),
        get("mono_ns")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
    )
}

/// Every `wall=` row of the log files, newest first.
pub fn rows(directory: &Path) -> Result<Vec<String>> {
    let report = |error| format!("{}: {error}", directory.display());
    let mut names = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(report)? {
        let entry = entry.map_err(report)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("crash-") && re(r"^.+\.log(\.[12])?$").is_match(&name) {
            names.push(entry.path());
        }
    }

    names.sort_unstable();
    let mut found = Vec::new();
    for path in names {
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        for row in String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|row| row.starts_with("wall="))
        {
            found.push((key(row), row.to_owned()));
        }
    }

    found.sort_by(|((wall_a, mono_a), _), ((wall_b, mono_b), _)| {
        wall_b.total_cmp(wall_a).then_with(|| mono_b.cmp(mono_a))
    });
    Ok(found.into_iter().map(|(_, row)| row).collect())
}

/// The summary text for `rows`, restricted to `level` ("" for warnings and errors).
pub fn summary(rows: &[String], level: &str) -> String {
    let unknown = |text: String| {
        if text.is_empty() {
            "unknown".to_string()
        } else {
            text
        }
    };
    let (mut session, mut commit, mut renderer) = (String::new(), String::new(), String::new());
    let mut outputs: Vec<(String, String)> = Vec::new();
    let mut known_outputs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut groups: Vec<(String, Vec<&String>)> = Vec::new();

    for row in rows {
        let (component, category) = (field(row, "component"), field(row, "category"));
        let wm = component == "wm";

        if wm && category == "startup" {
            if session.is_empty() {
                session = field(row, "session");
            }

            if commit.is_empty() {
                commit = field(row, "commit");
            }

            if row.ends_with(" msg=starting") {
                break;
            }
        }

        if wm && category == "renderer" && renderer.is_empty() {
            renderer = field(row, "renderer");
        }

        if wm && category == "output" && row.ends_with(" msg=output ready") {
            let name = field(row, "name");

            if known_outputs.insert(name.clone()) {
                outputs.push((
                    name,
                    format!("{}x{}", field(row, "width"), field(row, "height")),
                ));
            }
        }

        let row_level = field(row, "level");

        if matches!(row_level.as_str(), "Warn" | "Error")
            && (level.is_empty() || level == row_level.to_lowercase())
        {
            match groups.iter_mut().find(|(name, _)| *name == category) {
                Some((_, records)) => records.push(row),
                None => groups.push((category, vec![row])),
            }
        }
    }

    let shown: Vec<String> = outputs
        .iter()
        .map(|(name, size)| format!("{name} {size}"))
        .collect();
    let mut text = format!(
        "Session {} | Build {} | Renderer {} | Outputs {}\n",
        unknown(session),
        unknown(commit),
        unknown(renderer),
        unknown(shown.join(", "))
    );

    for (category, records) in groups {
        let _ = write!(text, "\n[{category}]\n");

        for record in records.iter().rev() {
            text.push_str(record);
            text.push('\n');
        }
    }

    text
}

pub fn run(args: &[String]) -> Result<()> {
    let level = match args {
        [] => String::new(),
        [flag, level]
            if flag == "--level"
                && matches!(level.to_ascii_lowercase().as_str(), "warn" | "error") =>
        {
            level.to_ascii_lowercase()
        }
        _ => return Err("usage: problems [--level warn|error]".into()),
    };

    print!("{}", summary(&rows(&log_dir()?)?, &level));

    Ok(())
}
