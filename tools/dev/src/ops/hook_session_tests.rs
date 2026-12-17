//! Cases for the session-status hooks (port of the former session_status_test.py).

use super::hook_session::{pre, slim};
use crate::common::json::Json;

fn denied(text: &str) -> bool {
    !pre(&Json::parse(text).unwrap()).out.is_empty()
}

#[test]
fn pre_needs_kinds_and_a_small_limit() {
    assert!(denied(r#"{"tool_input":{"session_id":"a"}}"#));
    assert!(denied(r#"{"tool_input":{"kinds":["user"],"limit":100}}"#));
    assert!(denied(r#"{"tool_input":{"kinds":["user"]}}"#));
    assert!(!denied(r#"{"tool_input":{"kinds":["user"],"limit":20}}"#));
    assert!(
        pre(&Json::parse(r#"{"tool_input":{}}"#).unwrap())
            .out
            .contains("permissionDecision")
    );
}

#[test]
fn slim_summarizes_status_result_and_errors() {
    let raw = format!(
        r#"{{"data":[{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}},{{"type":"result","result":"done"}},{{"id":"s1","status_bucket":"working","error":"boom"}}]}}"#,
        "x".repeat(500)
    );
    let out = slim(&raw).unwrap().join("\n");
    assert!(out.contains("s1 status_bucket=working"));
    assert!(out.contains("last result: done"));
    assert!(out.contains("error: boom"));
    assert!(out.contains(&"x".repeat(300)));
    assert!(!out.contains(&"x".repeat(301)));
}

#[test]
fn unparseable_output_is_left_untouched() {
    assert!(slim("not json").is_err());
}
