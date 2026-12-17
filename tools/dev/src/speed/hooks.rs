//! Hook latency: the median of warm runs of every hook command in `.claude/settings.json`.

use super::rows::{Row, median, time_command};
use crate::common::json::Json;
use crate::common::repo;
use std::collections::HashSet;
use std::process::Command;

const RUNS: usize = 20;
const SETTINGS: &str = ".claude/settings.json";

/// Every distinct hook command in the settings file, in file order.
pub fn commands(settings: &str) -> Vec<String> {
    let Ok(json) = Json::parse(settings) else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (_, groups) in json.get("hooks").fields() {
        for group in groups.items() {
            for hook in group.get("hooks").items() {
                let command = hook.get("command").as_str().unwrap_or_default();

                if !command.is_empty() && seen.insert(command.to_string()) {
                    found.push(command.to_string());
                }
            }
        }
    }

    found
}

/// A short metric label: the subcommand after the launcher, else the command's first words.
pub fn label(command: &str) -> String {
    let short = match command.split_once("stilra-dev\" ") {
        Some((_, rest)) => rest.trim().to_string(),
        None => command
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" "),
    };

    format!("hook:{short}")
}

/// A representative event payload for the hook the command runs.
pub fn payload(command: &str) -> String {
    let root = repo::root().display();
    let event = if command.contains("hook-session") {
        r#""tool_name":"mcp__claude-code-remote__list_events","tool_input":{"session_id":"session_speed"}"#
            .to_string()
    } else if command.contains("hook-token") {
        format!(r#""tool_name":"Read","tool_input":{{"file_path":"{root}/docs/vision.md"}}"#)
    } else if command.contains("hook-turn") {
        r#""tool_calls":[{"tool_name":"Read"}]"#.to_string()
    } else {
        r#""tool_name":"Bash","tool_input":{"command":"cargo check -p stilra-sys"}"#.to_string()
    };

    format!(r#"{{"session_id":"speed-harness","hook_event_name":"PreToolUse",{event}}}"#)
}

pub(super) fn run_once(command: &str) -> Result<f64, String> {
    let mut shell = Command::new("bash");
    shell
        .args(["-c", command])
        .env("CLAUDE_PROJECT_DIR", repo::root());

    time_command(&mut shell, Some(&payload(command)))
}

/// One row per distinct hook command: the median of `RUNS` timed runs after a warm-up run.
pub fn measure() -> Vec<Row> {
    let Ok(settings) = std::fs::read_to_string(SETTINGS) else {
        return vec![Row::failed("hook", format!("cannot read {SETTINGS}"))];
    };

    commands(&settings)
        .iter()
        .map(|command| {
            let name = label(command);
            let samples: Result<Vec<f64>, String> = std::iter::once(run_once(command))
                .chain((0..RUNS).map(|_| run_once(command)))
                .skip(1)
                .collect();

            match samples {
                Ok(mut samples) => {
                    Row::new(name, median(&mut samples), format!("median of {RUNS}"))
                }
                Err(error) => Row::failed(name, error),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[
        {"type":"command","command":"\"$CLAUDE_PROJECT_DIR/tools/scripts/dev/stilra-dev\" hook-bash"}]}],
        "PostToolUse":[{"hooks":[{"type":"command","command":"\"$CLAUDE_PROJECT_DIR/tools/scripts/dev/stilra-dev\" hook-bash"},
        {"type":"command","command":"cat x.md"}]}]}}"#;

    #[test]
    fn commands_are_distinct_and_labelled() {
        let found = commands(SAMPLE);

        assert_eq!(found.len(), 2);
        assert_eq!(label(&found[0]), "hook:hook-bash");
        assert_eq!(label(&found[1]), "hook:cat x.md");
    }

    #[test]
    fn payload_is_valid_json_for_every_hook() {
        for command in ["hook-bash", "hook-token", "hook-turn", "hook-session pre"] {
            assert!(Json::parse(&payload(command)).is_ok(), "{command}");
        }
    }
}
