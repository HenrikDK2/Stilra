//! Worker Stop guard through the built binary. Rule -> test table: docs/workflow/hooks.md.

mod support;

use support::{Repo, assert_allowed, blocked_stop, stop};

#[test]
fn worker_stop_guard_requires_a_valid_handoff() {
    let repo = Repo::new("worker/x", "w");
    assert_allowed(&stop(&repo, "worker-stop-guard"), "no brief: not a worker");

    repo.write(".target/worker/brief", "- [ ] a\n- [x] b\n");
    blocked_stop(
        &stop(&repo, "worker-stop-guard"),
        "Brief open:\\n- [ ] a",
        "no handoff file",
    );

    for (state, needle) in [
        ("bogus", "must start with"),
        ("blocked: x", "must start with"),
        ("done HEAD", "Unfinished brief items"),
    ] {
        repo.write(".target/worker/handoff", state);
        blocked_stop(&stop(&repo, "worker-stop-guard"), needle, state);
    }

    for state in [
        "blocked: needs a decision from the lead",
        "waiting: question sent to the lead",
    ] {
        repo.write(".target/worker/handoff", state);
        assert_allowed(&stop(&repo, "worker-stop-guard"), state);
    }
}

#[test]
fn worker_stop_guard_waits_for_background_jobs() {
    let repo = Repo::new("worker/x", "w");
    repo.write(".target/worker/brief", "- [ ] a\n");
    repo.write(
        ".target/worker/handoff",
        "blocked: needs a decision from the lead",
    );
    repo.write(".target/worker/waiting", &std::process::id().to_string());
    blocked_stop(&stop(&repo, "worker-stop-guard"), "still runs", "live pid");
    repo.write(".target/worker/waiting", "999999999");
    assert_allowed(&stop(&repo, "worker-stop-guard"), "dead pid");
}

#[test]
fn worker_stop_guard_done_needs_pushed_clean_gated_head() {
    let repo = Repo::new("worker/x", "w");
    repo.with_origin();
    repo.write(".target/worker/brief", "- [x] a\n");
    let head = repo.git(&["rev-parse", "HEAD"]);
    let done = format!("done {}", &head[..9]);

    repo.write(".target/worker/handoff", "done 0000000");
    blocked_stop(
        &stop(&repo, "worker-stop-guard"),
        "names no commit",
        "unknown sha",
    );

    repo.write(
        ".target/worker/handoff",
        &format!("done {}", &repo.git(&["rev-parse", "HEAD~0"])[..9]),
    );
    repo.commit("later");
    blocked_stop(&stop(&repo, "worker-stop-guard"), "HEAD is", "stale sha");

    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.write(".target/worker/handoff", &format!("done {}", &head[..9]));
    blocked_stop(
        &stop(&repo, "worker-stop-guard"),
        "HEAD is not pushed",
        "unpushed",
    );

    repo.git(&["push", "-q", "origin", "HEAD"]);
    repo.write("README.md", "dirty\n");
    blocked_stop(
        &stop(&repo, "worker-stop-guard"),
        "Tracked changes are uncommitted",
        "dirty",
    );
    repo.git(&["checkout", "--", "README.md"]);
    blocked_stop(
        &stop(&repo, "worker-stop-guard"),
        "No lint pass recorded",
        "no gate record",
    );

    let tree = repo.git(&["rev-parse", "HEAD^{tree}"]);
    repo.write(
        ".target/gate-cache/lint-pass-1",
        &format!("{{\"tree\":\"{tree}\"}}"),
    );
    assert_allowed(&stop(&repo, "worker-stop-guard"), &done);
}
