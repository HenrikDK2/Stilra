//! The single-agent handoff remains readable and writable at its documented location.

mod support;

use std::process::Command;
use support::{Repo, blocked_stop, stop};

const PATH: &str = "docs/workflow/handoff.md";
const HANDOFF: &str = "# Handoff (single agent, branch `WIP`)\n\n## Workers\n- none\n";

fn run(repo: &Repo, args: &[&str]) {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(args)
        .current_dir(&repo.dir)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn single_agent_handoff_reloads_and_guards_uncommitted_changes() {
    let repo = Repo::new("WIP", "handoff");
    repo.write(PATH, HANDOFF);
    repo.write("docs/workflow/lead.md", "# Lead\n## Startup\n");
    repo.commit("handoff");

    let reload = repo.hook("reload-instructions", "{\"source\":\"compact\"}");
    assert!(reload.stdout.contains("single agent, branch `WIP`"));
    assert!(stop(&repo, "compact-focus").stdout.contains(PATH));
    repo.write(PATH, &format!("{HANDOFF}- pending cleanup\n"));
    blocked_stop(&stop(&repo, "lead-stop-guard"), PATH, "edited handoff");
}

#[test]
fn handoff_writers_commit_the_document_under_docs() {
    let repo = Repo::new("WIP", "writers");
    repo.git(&["config", "user.name", "t"]);
    repo.git(&["config", "user.email", "t@t"]);
    repo.write(PATH, HANDOFF);
    repo.commit("handoff");

    run(
        &repo,
        &["lead-event", "cleanup verified", "--commit", "--no-push"],
    );
    let committed = repo.git(&["show", &format!("HEAD:{PATH}")]);
    assert!(committed.contains("- cleanup verified"));

    run(&repo, &["state", "set", "cleanup", "status=running"]);
    run(&repo, &["lead-event", "--sync", "--no-push"]);
    let committed = repo.git(&["show", &format!("HEAD:{PATH}")]);
    assert!(committed.contains("cleanup") && committed.contains("running"));
    assert!(repo.git(&["status", "--porcelain"]).is_empty());
}
