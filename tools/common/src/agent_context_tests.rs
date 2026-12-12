use super::{Phase, load};
use std::{fs, path::PathBuf};

fn fixture(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("stilra-role-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let docs = root.join("docs/workflow");
    fs::create_dir_all(&docs).unwrap();
    fs::write(
        docs.join("worker.md"),
        concat!(
            "## Rules\nshared\n## Plan before editing\nplan\n",
            "## Single-agent handoff\nsolo only\n## Cloud worker\ncloud only\n",
            "## Handoff\nevidence\n"
        ),
    )
    .unwrap();
    fs::write(docs.join("lead.md"), "## Startup\nlead only\n").unwrap();
    fs::write(
        docs.join("handoff.md"),
        "# Handoff (single agent, branch `WIP`)\n## Tasks\n- [x] old\n- [ ] active\n- [ ] future\n",
    )
    .unwrap();

    root
}

#[test]
fn handoff_request_loads_one_task_and_switches_role() {
    let root = fixture("switch");
    assert!(
        load(&root, "a", "WIP", Phase::Start, "startup")
            .unwrap()
            .is_none()
    );
    let body = load(&root, "a", "WIP", Phase::Prompt, "Fix tasks in handoff")
        .unwrap()
        .unwrap();

    assert!(body.contains("solo only") && body.contains("- [ ] active"));
    assert!(!body.contains("cloud only") && !body.contains("future"));
    assert!(
        load(&root, "a", "WIP", Phase::Prompt, "continue")
            .unwrap()
            .is_none()
    );
    let lead = load(&root, "a", "WIP", Phase::Prompt, "You are the lead.")
        .unwrap()
        .unwrap();
    assert!(lead.contains("lead only") && !lead.contains("solo only"));
    let resumed = load(&root, "a", "WIP", Phase::Start, "compact")
        .unwrap()
        .unwrap();
    assert!(resumed.contains("lead only"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn delegated_role_and_session_isolation_survive_fallback() {
    let root = fixture("guard");
    let body = load(&root, "a", "worker/fix", Phase::Guard, "")
        .unwrap()
        .unwrap();
    assert!(body.contains("cloud only") && !body.contains("lead only"));
    assert!(
        load(&root, "a", "worker/fix", Phase::Guard, "")
            .unwrap()
            .is_none()
    );
    assert!(
        load(&root, "b", "worker/fix", Phase::Guard, "")
            .unwrap()
            .is_some()
    );
    let conflict = load(&root, "a", "worker/fix", Phase::Prompt, "role: lead")
        .unwrap()
        .unwrap();
    assert!(conflict.contains("remains worker") && !conflict.contains("lead only"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn task_progress_does_not_repeat_role_rules() {
    let root = fixture("advance");
    load(&root, "a", "WIP", Phase::Prompt, "Fix tasks in handoff").unwrap();
    let path = root.join("docs/workflow/handoff.md");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("- [ ] active", "- [x] active");
    fs::write(path, text).unwrap();
    let next = load(&root, "a", "WIP", Phase::Guard, "").unwrap().unwrap();

    assert!(next.contains("- [ ] future"));
    assert!(!next.contains("solo only"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn handoff_defaults_to_solo_unless_lead_was_explicitly_assigned() {
    let root = fixture("intent");
    fs::write(
        root.join("docs/workflow/handoff.md"),
        "# Handoff\n## Base\n- `main`\n",
    )
    .unwrap();
    load(&root, "a", "main", Phase::Prompt, "Inspect state").unwrap();
    let direct = load(&root, "a", "main", Phase::Prompt, "Fix tasks in handoff")
        .unwrap()
        .unwrap();
    assert!(direct.contains("solo only"));
    load(&root, "a", "main", Phase::Prompt, "You are the lead.").unwrap();
    assert!(
        load(&root, "a", "main", Phase::Prompt, "Fix tasks in handoff")
            .unwrap()
            .is_none()
    );
    fs::remove_dir_all(root).unwrap();
}
