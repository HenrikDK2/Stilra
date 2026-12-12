//! Workflow hooks through the built binary: message and session guards, Stop guards.
//! Rule -> test table: docs/workflow/hooks.md.

mod support;

use support::{Repo, assert_allowed, assert_blocked, blocked_stop, quote, stop};

fn event(tool_input: &str, repo: &Repo) -> String {
    format!(
        "{{\"tool_input\":{tool_input},\"cwd\":{}}}",
        quote(&repo.dir.display().to_string())
    )
}

fn denied(run: &support::Run, needle: &str, what: &str) {
    assert_eq!(run.code, 0, "{what}");
    assert!(
        run.stdout.contains("\"permissionDecision\":\"deny\""),
        "{what}: not denied: {}",
        run.stdout
    );
    assert!(
        run.stdout.contains(needle),
        "{what}: {} lacks {needle}",
        run.stdout
    );
}

// --- message-size-guard ------------------------------------------------------------------------

#[test]
fn message_guard_advises_without_blocking_long_messages() {
    let repo = Repo::new("worker/x", "w");
    let long = format!("{{\"message\":\"{}\"}}", "x".repeat(601));
    let edge = format!("{{\"message\":\"{}\"}}", "x".repeat(600));
    let wide = format!("{{\"message\":\"{}\"}}", "é".repeat(301));

    assert_allowed(
        &repo.hook("message-size-guard", &event(&long, &repo)),
        "unbriefed lead may write long",
    );
    repo.write(".target/worker/brief", "- [ ] a\n");
    for (input, size) in [(&long, 601), (&wide, 602)] {
        let run = repo.hook("message-size-guard", &event(input, &repo));
        assert_eq!(run.code, 0);
        assert!(run.stdout.contains("additionalContext"));
        assert!(run.stdout.contains(&format!("Message is {size} B")));
        assert!(!run.stdout.contains("permissionDecision"));
    }
    assert_allowed(
        &repo.hook("message-size-guard", &event(&edge, &repo)),
        "exactly 600 B",
    );
}

// --- session-revision-guard --------------------------------------------------------------------

const GOOD: &str = "\"outcome_branch\":\"worker/a\",\"model\":\"claude-x-1\",\"effort\":\"medium\",\
\"permission_mode\":\"auto\",\"tags\":[\"stilra-perf\"],\"prompt\":\"goal: x\\nacceptance: y\"";

fn session(repo: &Repo, revision: &str, rest: &str) -> support::Run {
    repo.hook(
        "session-revision-guard",
        &event(
            &format!("{{\"source_revision\":\"{revision}\",{rest}}}"),
            repo,
        ),
    )
}

#[test]
fn session_guard_refuses_revisions_the_remote_cannot_serve() {
    let repo = Repo::new("main", "r");
    repo.with_origin();
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("local only");
    let local = repo.git(&["rev-parse", "HEAD"]);

    denied(&session(&repo, &head[..10], GOOD), "short SHA", "short sha");
    denied(
        &session(&repo, &"0".repeat(40), GOOD),
        "is not a commit here",
        "mistyped sha",
    );
    denied(
        &session(&repo, &local, GOOD),
        "is not pushed to any origin branch",
        "unpushed sha",
    );
    denied(
        &session(&repo, "no-such-branch", GOOD),
        "does not exist on origin",
        "unknown branch",
    );
}

#[test]
fn session_guard_requires_dispatch_fields() {
    let repo = Repo::new("main", "r");
    repo.with_origin();
    repo.write(
        "docs/workflow/handoff.md",
        "## Base\n- Models `claude-x-1`\n",
    );
    let head = repo.git(&["rev-parse", "HEAD"]);

    assert_allowed(&session(&repo, &head, GOOD), "complete dispatch");

    for effort in ["low", "high", "xhigh", "max"] {
        let input = GOOD.replace("medium", effort);
        assert_allowed(&session(&repo, &head, &input), effort);
    }

    for (rest, needle) in [
        ("\"model\":\"claude-x-1\"", "set outcome_branch"),
        (&GOOD.replace("claude-x-1", "sonnet"), "is not an exact ID"),
        (
            &GOOD.replace("claude-x-1", "claude-y-9"),
            "not on the handoff Base",
        ),
        (
            &GOOD.replace("medium", "inherit"),
            "set explicit supported effort",
        ),
        (
            &GOOD.replace("medium", "unknown"),
            "set explicit supported effort",
        ),
        (&GOOD.replace("auto", "default"), "set permission_mode"),
        (&GOOD.replace("stilra-perf", "other"), "add tag"),
        (&GOOD.replace("acceptance:", "goal:"), "`acceptance:` key"),
    ] {
        denied(&session(&repo, &head, rest), needle, needle);
    }

    let long = GOOD.replace("goal: x", &format!("goal: {}", "z".repeat(4100)));
    let run = session(&repo, &head, &long);
    assert!(
        run.stdout.contains("additionalContext") && run.stdout.contains("brief is"),
        "{}",
        run.stdout
    );
    assert_eq!(run.code, 0);
}

// --- lead-stop-guard ---------------------------------------------------------------------------

const HANDOFF: &str = "# H\n## Base\n- branch `lead`\n## Workers\nnone\n";

fn lead() -> Repo {
    let repo = Repo::new("lead", "l");
    repo.write("docs/workflow/handoff.md", HANDOFF);
    repo.commit("handoff");
    repo.with_origin();

    repo
}

#[test]
fn lead_stop_guard_keeps_the_handoff_current() {
    let repo = lead();
    assert_allowed(&stop(&repo, "lead-stop-guard"), "clean");

    repo.write("docs/workflow/handoff.md", &format!("{HANDOFF}edit\n"));
    blocked_stop(
        &stop(&repo, "lead-stop-guard"),
        "Commit and push the edited",
        "uncommitted handoff",
    );
    repo.commit("handoff edit");
    repo.git(&["push", "-q", "origin", "HEAD"]);

    repo.write("src.rs", "fn main() {}\n");
    repo.commit("work");
    blocked_stop(
        &stop(&repo, "lead-stop-guard"),
        "1 commit(s) landed after the last",
        "stale handoff",
    );

    repo.write("docs/workflow/handoff.md", &format!("{HANDOFF}edit2\n"));
    repo.commit("handoff again");
    blocked_stop(
        &stop(&repo, "lead-stop-guard"),
        "Unpushed commits",
        "unpushed",
    );
    repo.git(&["push", "-q", "origin", "HEAD"]);
    assert_allowed(&stop(&repo, "lead-stop-guard"), "synced");

    repo.write(".target/plan.md", "plan\n");
    assert_allowed(
        &stop(&repo, "lead-stop-guard"),
        "untracked scratch plans carry no committed state",
    );
}

#[test]
fn lead_stop_guard_lets_running_gates_finish_and_skips_workers() {
    let repo = lead();
    repo.write("src.rs", "x\n");
    repo.commit("work");
    blocked_stop(&stop(&repo, "lead-stop-guard"), "commit(s) landed", "stale");

    repo.write(".target/lead/gating", &std::process::id().to_string());
    assert_allowed(&stop(&repo, "lead-stop-guard"), "gating pid alive");
    std::fs::remove_file(repo.dir.join(".target/lead/gating")).unwrap();

    repo.write(".target/worker/brief", "- [ ] a\n");
    assert_allowed(
        &stop(&repo, "lead-stop-guard"),
        "briefed worker is not the lead",
    );
}

#[test]
fn lead_merge_check_lists_waiting_work_after_a_merge() {
    let repo = lead();
    repo.write(
        "docs/workflow/handoff.md",
        "## Base\n- `lead`\n- queued: thing A\n- done: thing B\n",
    );
    let merged = concat!(
        "{\"tool_name\":\"Bash\",",
        "\"tool_input\":{\"command\":\"git merge x && echo ok\"},\"tool_response\":{}}"
    );
    let run = repo.hook("lead-merge-check", merged);
    assert!(
        run.stdout.contains("queued: thing A") && !run.stdout.contains("thing B"),
        "{}",
        run.stdout
    );

    let other = merged.replace("git merge x", "git merge-base a b");
    assert_allowed(
        &repo.hook("lead-merge-check", &other),
        "merge-base is not a merge",
    );
    let interrupted = merged.replace(
        "\"tool_response\":{}",
        "\"tool_response\":{\"interrupted\":true}",
    );
    assert_allowed(&repo.hook("lead-merge-check", &interrupted), "interrupted");
}

// --- compaction and reload ---------------------------------------------------------------------

#[test]
fn compact_and_reload_target_the_right_role() {
    let repo = lead();
    repo.write("docs/workflow/lead.md", "# Lead\n## Startup\nx\n");
    repo.write(
        "docs/workflow/handoff.md",
        "# H `lead`\n## Owner\no\n## Base\n- `lead`\n",
    );
    let compact = stop(&repo, "compact-focus");
    assert!(
        compact
            .stdout
            .starts_with("Compaction summary for the lead"),
        "{}",
        compact.stdout
    );
    let reload = repo.hook(
        "reload-instructions",
        &event("{\"source\":\"compact\"}", &repo),
    );
    assert!(
        reload.stdout.contains("You are the lead") && reload.stdout.contains("Startup"),
        "{}",
        reload.stdout
    );

    repo.write(".target/worker/brief", "- [ ] a\n");
    assert!(
        stop(&repo, "compact-focus")
            .stdout
            .starts_with("Compaction summary for a worker")
    );
    repo.write(
        "docs/workflow/worker.md",
        concat!(
            "## Rules\nshared\n## Plan before editing\nplan\n",
            "## Cloud worker\nworker only\n## Handoff\nevidence\n"
        ),
    );
    let worker = repo.hook("reload-instructions", &event("{}", &repo));
    assert!(worker.stdout.contains("worker only") && !worker.stdout.contains("You are the lead"));
    let _ = assert_blocked;
}
