//! Session inputs of the tool cost model: calls per average session from Claude transcripts
//! and the probability that a tool's crate is built in a session.

use crate::common::json::Json;
use std::path::Path;
use std::process::Command;

/// Tools in table order.
pub const TOOLS: [&str; 6] = ["hook", "ctx", "q", "dev", "just", "launcher"];
/// Defaults when too few transcripts exist: hook-pre, ctx, q, dev, just lint, launcher.
pub const DEFAULTS: [f64; 6] = [300.0, 30.0, 0.0, 20.0, 5.0, 0.0];
/// Sessions needed before transcripts replace the defaults.
const MIN_SESSIONS: usize = 3;
/// Commits of dev history that decide the build probability.
pub const COMMITS: usize = 20;
const HOOKED: [&str; 5] = ["Read", "Grep", "Agent", "Task", "Bash"];

/// Per-tool call counts of one transcript, in `TOOLS` order.
pub fn count(transcript: &str) -> [f64; 6] {
    let mut counts = [0.0; 6];

    for line in transcript.lines().filter(|l| l.contains("\"tool_use\"")) {
        let Ok(json) = Json::parse(line) else {
            continue;
        };

        for block in json.get("message").get("content").items() {
            if block.get("type").as_str() != Some("tool_use") {
                continue;
            }

            let name = block.get("name").as_str().unwrap_or_default();
            counts[0] += f64::from(u8::from(HOOKED.contains(&name)));

            if name == "Bash" {
                let command = block
                    .get("input")
                    .get("command")
                    .as_str()
                    .unwrap_or_default();

                for (slot, hit) in bash_hits(command).into_iter().enumerate() {
                    counts[slot + 1] += f64::from(u8::from(hit));
                }
            }
        }
    }

    counts
}

/// Which of ctx, q, dev, just and launcher one Bash command invokes.
fn bash_hits(command: &str) -> [bool; 5] {
    let word = |needle: &str| {
        command.starts_with(needle)
            || command.contains(&format!(" {needle}"))
            || command.contains(&format!("/{needle}"))
    };
    let ctx = word("ctx ") || command.contains("bin/agent");
    let q = word("q ") || command.contains("scripts/dev/run ");
    let dev = command.contains("scripts/dev/dev ");
    let just = word("just ");

    [
        ctx,
        q,
        dev,
        just,
        ctx || q || dev || just || command.contains("stilra-dev"),
    ]
}

/// Average calls per session over the transcripts under `root`/*/*.jsonl, and their count;
/// the defaults (and 0 sessions) when fewer than `MIN_SESSIONS` exist.
pub fn average(root: &Path) -> ([f64; 6], usize) {
    let mut total = [0.0; 6];
    let mut sessions = 0;
    let files = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|dir| std::fs::read_dir(dir.path()).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"));

    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let counts = count(&text);

        if counts[0] > 0.0 {
            sessions += 1;
            total.iter_mut().zip(counts).for_each(|(sum, n)| *sum += n);
        }
    }

    if sessions < MIN_SESSIONS {
        return (DEFAULTS, 0);
    }

    (total.map(|sum| sum / sessions as f64), sessions)
}

/// 1 when a path under `paths` changed in the last `COMMITS` commits of dev, else 0.1.
pub fn built_probability(paths: &[&str]) -> f64 {
    let base = ["origin/dev", "dev", "HEAD"]
        .into_iter()
        .find(|r| git_ok(&["rev-parse", "--verify", "-q", r]))
        .unwrap_or("HEAD");
    let range = format!("{base}~{COMMITS}..{base}");
    let mut args = vec!["diff", "--quiet", &range, "--"];
    args.extend(paths);

    if git_ok(&args) { 0.1 } else { 1.0 }
}

fn git_ok(args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(command: &str) -> String {
        format!(
            r#"{{"message":{{"content":[{{"type":"tool_use","name":"Bash","input":{{"command":"{command}"}}}}]}}}}"#
        )
    }

    #[test]
    fn counts_hooks_and_tools() {
        let text = [
            bash("just ctx show x"),
            bash("bin/agent read AGENTS.md 1-9"),
            bash("tools/scripts/dev/q -s cargo test"),
            bash("tools/scripts/dev/dev cargo check"),
            bash("ls"),
        ]
        .join("\n");
        let counts = count(&text);

        assert_eq!(counts, [5.0, 2.0, 1.0, 1.0, 1.0, 4.0]);
    }

    #[test]
    fn few_sessions_use_defaults() {
        let (counts, sessions) = average(Path::new("/nonexistent"));

        assert_eq!((counts, sessions), (DEFAULTS, 0));
    }
}
