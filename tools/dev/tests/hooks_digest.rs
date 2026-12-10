//! Result-digest hook through the built binary. Rule -> test table: docs/workflow/hooks.md.

mod support;

use support::{Repo, assert_allowed, quote};

fn digest_event(tool: &str, text: &str) -> String {
    format!(
        "{{\"tool_name\":\"mcp__claude-code-remote__{tool}\",\
         \"tool_response\":[{{\"type\":\"text\",\"text\":{}}}]}}",
        quote(text)
    )
}

#[test]
fn digest_replaces_big_results_and_saves_the_raw_one() {
    let repo = Repo::new("lead", "l");
    let bulk = "p".repeat(3000);
    let record = format!(
        "{{\"id\":\"session_01A\",\"title\":\"T\",\
         \"session_status\":\"SESSION_STATUS_IDLE\",\
         \"external_metadata\":{{\"bulk\":\"{bulk}\",\"cost_usd\":1.23456}}}}"
    );
    let run = repo.hook("result-digest", &digest_event("get_session", &record));

    assert_eq!(run.code, 0);
    assert!(
        run.stdout.contains("[digest get_session]"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("id=session_01A") && run.stdout.contains("status=IDLE"),
        "{}",
        run.stdout
    );
    assert!(run.stdout.contains("cost_usd=1.23"), "{}", run.stdout);
    assert!(!run.stdout.contains(&bulk), "bulk must be dropped");
    assert!(run.stdout.len() < 700, "digest is {} B", run.stdout.len());
    let saved = std::fs::read_dir(repo.dir.join(".target/lead/tool-results"))
        .unwrap()
        .count();
    assert_eq!(saved, 1);
}

#[test]
fn digest_fails_open() {
    let repo = Repo::new("lead", "l");
    let small = "{\"id\":\"session_01A\",\"title\":\"T\"}";

    for (name, input) in [
        ("garbage stdin", "not json".to_string()),
        (
            "small result: digest would not be smaller",
            digest_event("get_session", small),
        ),
        (
            "unknown tool",
            digest_event(
                "send_message",
                &format!("{{\"id\":\"session_1\",\"x\":\"{}\"}}", "p".repeat(3000)),
            ),
        ),
        (
            "no JSON object",
            digest_event("get_session", "plain text answer"),
        ),
        (
            "other shape",
            digest_event(
                "get_session",
                &format!("{{\"x\":\"{}\"}}", "p".repeat(3000)),
            ),
        ),
    ] {
        assert_allowed(&repo.hook("result-digest", &input), name);
    }

    assert!(
        !repo.dir.join(".target/lead/tool-results").exists(),
        "nothing saved when passing through"
    );
}

#[test]
fn digest_event_results_keep_the_600_character_cap() {
    let repo = Repo::new("lead", "l");
    let text = "word ".repeat(400);
    let page = format!(
        "{{\"data\":[{{\"created_at\":\"2026-01-01\",\"result\":{{\"is_error\":false,\
         \"stop_reason\":\"end_turn\",\"num_turns\":3,\
         \"result\":\"{text}\",\"padding\":\"{}\"}}}}],\"has_more\":false}}",
        "q".repeat(2500)
    );
    let run = repo.hook("result-digest", &digest_event("list_events", &page));

    assert!(
        run.stdout.contains("stop=end_turn turns=3"),
        "{}",
        run.stdout
    );
    assert!(
        !run.stdout.contains(&"word ".repeat(150)),
        "result text must be cut at 600 characters"
    );
    assert!(run.stdout.contains('…'));
}
