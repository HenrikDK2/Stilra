//! Untrusted ledger metadata cannot widen context or cross agent sessions.

use super::{
    RECEIPT, SESSION, assert_failed_without_update, context, field, fixture, receipt, recorded,
};

fn replace_once(source: &str, from: &str, to: &str) -> String {
    assert!(
        source.contains(from),
        "missing manifest fixture field: {from}"
    );

    source.replacen(from, to, 1)
}

fn malformed_examples(valid: &str) -> Vec<String> {
    let hash = field(valid, "AGENTS.md");
    let doc = format!("\"AGENTS.md\":\"{hash}\"");
    let mut cases = vec![
        String::new(),
        "{broken".to_string(),
        "{}".to_string(),
        replace_once(valid, "\"version\":1", "\"version\":2"),
        replace_once(valid, "\"version\":1", "\"version\":\"1\""),
        replace_once(valid, "{", "{\"unexpected\":true,"),
        replace_once(valid, "{", "{\"version\":1,"),
        replace_once(valid, &doc, "\"AGENTS.md\":\"bad-hash\""),
        replace_once(valid, &doc, "\"AGENTS.md\":12"),
        replace_once(valid, &doc, &format!("{doc},{doc}")),
        replace_once(valid, &format!("\"session\":\"{SESSION}\","), ""),
        format!(
            "{{\"version\":1,\"role\":\"worker\",\"session\":\"{SESSION}\",\"packet_sha256\":\"{}\",\"documents\":[]}}",
            field(valid, "packet_sha256")
        ),
    ];

    for path in [
        "private.txt",
        "../outside",
        "/etc/passwd",
        "docs/agents/LEAD.md",
        "docs/agents/README.md",
    ] {
        cases.push(replace_once(
            valid,
            &doc,
            &format!("{doc},\"{path}\":\"{hash}\""),
        ));
    }

    for invalid_hash in ["f".to_string(), "g".repeat(64), "A".repeat(64)] {
        cases.push(replace_once(
            valid,
            &format!("\"packet_sha256\":\"{}\"", field(valid, "packet_sha256")),
            &format!("\"packet_sha256\":\"{invalid_hash}\""),
        ));
    }

    cases
}

#[test]
fn malformed_or_untrusted_ledger_entries_fail_without_publishing() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    repo.write("private.txt", "PRIVATE_FILE_CONTENT");
    let before = receipt(&repo);
    let input = ".target/agent-context/untrusted.json";

    for malformed in malformed_examples(&before) {
        repo.write(input, &malformed);
        let run = context(
            &repo,
            &[
                "worker",
                "--session",
                SESSION,
                "--since",
                input,
                "--manifest",
                RECEIPT,
                "--area",
                "general",
            ],
        );
        assert_failed_without_update(&repo, &run, &before);
        assert!(!run.stderr.contains("PRIVATE_FILE_CONTENT"));
    }
}

#[test]
fn manifest_role_and_session_must_match_the_current_agent() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);

    for (role, session) in [("lead", SESSION), ("worker", "another-task")] {
        let run = context(
            &repo,
            &[
                role,
                "--session",
                session,
                "--since",
                RECEIPT,
                "--manifest",
                RECEIPT,
                "--area",
                "general",
            ],
        );
        assert_failed_without_update(&repo, &run, &before);
    }
}

#[test]
fn metadata_previews_reject_invalid_or_missing_manifests() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    let invalid = ".target/agent-context/invalid.json";
    repo.write(invalid, "{}");
    let invalid_utf8 = ".target/agent-context/invalid-utf8.json";
    std::fs::write(repo.dir.join(invalid_utf8), [0xff, 0xfe]).unwrap();

    for input in [invalid, invalid_utf8, ".target/agent-context/missing.json"] {
        for mode in ["--list", "--explain"] {
            let run = context(
                &repo,
                &[
                    "worker",
                    "--session",
                    SESSION,
                    "--since",
                    input,
                    mode,
                    "--area",
                    "general",
                ],
            );
            assert_failed_without_update(&repo, &run, &before);
        }
    }
}

#[test]
fn manifest_options_require_a_valid_explicit_session_and_scope() {
    let repo = fixture();
    recorded(&repo, &["--area", "general"]);
    let before = receipt(&repo);
    let invalid: &[&[&str]] = &[
        &["worker", "--manifest", RECEIPT, "--area", "general"],
        &["worker", "--since", RECEIPT, "--area", "general"],
        &["worker", "--session"],
        &["worker", "--session", SESSION, "--manifest"],
        &["worker", "--session", SESSION, "--since"],
        &["worker", "--session", SESSION, "--manifest", RECEIPT],
    ];

    for args in invalid {
        assert_failed_without_update(&repo, &context(&repo, args), &before);
    }

    for session in ["", "two agents", "../agent", "agent\nname", "æ"] {
        let run = context(
            &repo,
            &[
                "worker",
                "--session",
                session,
                "--manifest",
                RECEIPT,
                "--area",
                "general",
            ],
        );
        assert_failed_without_update(&repo, &run, &before);
    }
}
