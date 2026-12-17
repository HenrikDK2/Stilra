//! `hook-turn`: Claude Code PostToolBatch hook that reminds the agent to batch independent
//! tool calls. Counts consecutive batches holding one call per session; from the third on,
//! every third one adds a reminder as context. Never blocks; any error is ignored.

use super::hook_io::{Outcome, serve, specific};
use crate::common::json::Json;
use std::path::Path;
use std::process::ExitCode;

const LIMIT: u32 = 3;
const MSG: &str = "Several single-call turns in a row. Batch independent tool calls in one turn, \
and never send a turn only to say a background job is still running; wait for \
its notification. Dependent calls may stay separate.";

pub fn batch_size(data: &Json) -> usize {
    data.get("tool_calls").items().len().max(1)
}

pub fn next_count(count: u32, size: usize) -> u32 {
    if size == 1 { count + 1 } else { 0 }
}

/// The hook's response; the counter lives in `dir`.
pub fn respond(input: &str, dir: &Path) -> Outcome {
    let Ok(data) = Json::parse(input) else {
        return Outcome::allow();
    };

    let sid: String = match data.get("session_id") {
        Json::Str(s) => s.clone(),
        Json::Null => "x".to_string(),
        other => other.write(),
    }
    .chars()
    .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
    .collect();
    let path = dir.join(format!("stilra-turn-guard-{sid}"));
    let before = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    let count = next_count(before, batch_size(&data));

    if std::fs::write(&path, count.to_string()).is_err() {
        return Outcome::allow();
    }

    if count >= LIMIT && (count - LIMIT).is_multiple_of(3) {
        let note = vec![("additionalContext", Json::Str(MSG.to_string()))];

        return Outcome::json(&specific("PostToolBatch", note));
    }

    Outcome::allow()
}

pub fn run(_args: &[String]) -> ExitCode {
    serve(|input| respond(input, &std::env::temp_dir()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_size_counts_calls() {
        let size = |text: &str| batch_size(&Json::parse(text).unwrap());

        assert_eq!(size(r#"{"tool_calls":[1,2]}"#), 2);
        assert_eq!(size(r#"{"tool_calls":[1]}"#), 1);
        assert_eq!(size("{}"), 1);
    }

    #[test]
    fn a_batch_resets_the_count() {
        assert_eq!(next_count(2, 1), 3);
        assert_eq!(next_count(5, 2), 0);
    }

    #[test]
    fn reminds_on_the_third_single_call_and_every_third_after() {
        let dir = std::env::temp_dir().join(format!("stilra-turn-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = r#"{"session_id":"s/1"}"#;
        let fired: Vec<bool> = (0..7)
            .map(|_| !respond(input, &dir).out.is_empty())
            .collect();

        assert_eq!(fired, [false, false, true, false, false, true, false]);
        let again = respond(input, &dir);
        assert!(again.out.is_empty());
        let third = respond(input, &dir);
        assert!(third.out.contains("PostToolBatch") && third.out.contains("additionalContext"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
