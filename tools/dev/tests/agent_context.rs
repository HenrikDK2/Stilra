//! CLI contracts for role isolation, scoped documentation and fail-closed loading.

mod agent_incremental;
mod agent_scope;
mod support;

use std::process::Command;
use support::{Repo, Run};

const DOCUMENTS: &[&str] = &[
    "AGENTS.md",
    "docs/agents/SHARED.md",
    "docs/development/coding-style.md",
    "docs/development/documentation.md",
    "docs/development/architecture.md",
    "docs/development/checks.md",
    "docs/development/context.md",
    "docs/vision.md",
    "docs/contracts/files.md",
    "docs/contracts/session-lock.md",
    "docs/development/design.md",
    "docs/development/performance.md",
    "docs/development/hidden-workspaces.md",
    "docs/development/memory-profiling.md",
    "docs/development/nix-packaging.md",
    "docs/development/profiling.md",
    "docs/development/testing.md",
    "docs/development/README.md",
    "docs/usage/desktop.md",
    "docs/usage/files.md",
    "docs/usage/panel.md",
    "docs/usage/apps.md",
    "docs/usage/capture.md",
    "docs/usage/session.md",
    "docs/usage/shortcuts.md",
    "docs/usage/display.md",
    "docs/usage/troubleshooting.md",
    "docs/usage/configuration.md",
    "docs/usage/install.md",
    "docs/usage/nix.md",
    "docs/reference/source-map.md",
    "docs/reference/profiler-rules.md",
    "docs/reference/benchmark-weights.md",
    "docs/reference/trace.md",
];

fn fixture() -> Repo {
    let repo = Repo::new("test/agent-context", "agent-context");

    for path in DOCUMENTS {
        repo.write(path, &format!("# Fixture\n\nBODY:{path}\n"));
    }

    repo.write("AGENTS.md", "[Shared rules](docs/agents/SHARED.md)\n");
    repo.write("docs/agents/LEAD.md", "LEAD_POLICY_UNIQUE\n");
    repo.write("docs/agents/WORKER.md", "WORKER_POLICY_UNIQUE\n");
    repo.write("docs/agents/README.md", "OWNER_GUIDE_UNIQUE\n");
    repo.write("CLAUDE.md", "@AGENTS.md\n");
    repo.write(
        ".github/copilot-instructions.md",
        "[Contract](../AGENTS.md)\n",
    );

    repo
}

fn command(repo: &Repo, args: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(args)
        .current_dir(&repo.dir)
        .output()
        .unwrap();

    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn context(repo: &Repo, args: &[&str]) -> Run {
    let mut command_args = vec!["agent-context"];
    command_args.extend_from_slice(args);

    command(repo, &command_args)
}

#[test]
fn worker_context_excludes_lead_and_owner_bodies_even_when_selected_as_paths() {
    let repo = fixture();
    let run = context(
        &repo,
        &["worker", "docs/agents/LEAD.md", "docs/agents/README.md"],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("# Agent context: WORKER\n"));
    assert!(run.stdout.contains("WORKER_POLICY_UNIQUE"));
    assert!(!run.stdout.contains("LEAD_POLICY_UNIQUE"));
    assert!(!run.stdout.contains("OWNER_GUIDE_UNIQUE"));
    assert_eq!(run.stdout.matches("## Source: AGENTS.md\n").count(), 1);
    assert_eq!(
        run.stdout
            .matches("## Source: docs/agents/SHARED.md\n")
            .count(),
        1
    );
}

#[test]
fn lead_context_loads_only_the_lead_role() {
    let repo = fixture();
    let run = context(&repo, &["lead", "--area", "general"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("# Agent context: LEAD\n"));
    assert!(run.stdout.contains("LEAD_POLICY_UNIQUE"));
    assert!(!run.stdout.contains("WORKER_POLICY_UNIQUE"));
}

#[test]
fn maintenance_rules_are_mandatory_for_both_roles() {
    let repo = fixture();
    let guide = "docs/development/documentation.md";

    for role in ["lead", "worker"] {
        let run = context(&repo, &[role, "--area", "general", guide]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(
            run.stdout.matches(&format!("## Source: {guide}\n")).count(),
            1
        );
    }

    std::fs::remove_file(repo.dir.join(guide)).unwrap();

    for role in ["lead", "worker"] {
        let run = context(&repo, &[role, "--list", "--area", "general"]);
        assert_ne!(run.code, 0);
        assert!(run.stdout.is_empty());
        assert!(run.stderr.contains(guide));
    }
}

#[test]
fn list_matches_full_context_sources_without_embedding_document_bodies() {
    let repo = fixture();
    let full = context(&repo, &["worker", "--area", "input"]);
    let list = context(&repo, &["worker", "--area", "input", "--list"]);
    assert_eq!(full.code, 0, "{}", full.stderr);
    assert_eq!(list.code, 0, "{}", list.stderr);
    let sources: Vec<&str> = full
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix("## Source: "))
        .collect();
    let listed: Vec<&str> = list
        .stdout
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(listed, sources);
    assert!(!list.stdout.contains("BODY:"));
    assert!(!list.stdout.contains("WORKER_POLICY_UNIQUE"));
}

#[test]
fn missing_scoped_document_fails_before_any_output_in_both_modes() {
    let repo = fixture();
    std::fs::remove_file(repo.dir.join("docs/usage/files.md")).unwrap();

    for flags in [
        vec!["worker", "packages/file-manager/files"],
        vec![
            "worker",
            "--list",
            "--area",
            "ui",
            "packages/file-manager/files",
        ],
    ] {
        let run = context(&repo, &flags);
        assert_ne!(run.code, 0);
        assert!(run.stdout.is_empty(), "{}", run.stdout);
        assert!(run.stderr.contains("docs/usage/files.md"));
    }
}

#[test]
fn invalid_roles_scopes_options_and_unsafe_paths_fail_without_output() {
    let repo = fixture();
    let invalid: &[&[&str]] = &[
        &[],
        &["reviewer", "--area", "general"],
        &["worker"],
        &["worker", "--list"],
        &["worker", "--area"],
        &["worker", "--area", "unknown"],
        &["worker", "--all"],
        &["worker", "../outside"],
        &["worker", "packages/../outside"],
        &["worker", "/etc/passwd"],
        &["worker", "C:\\outside"],
        &["worker", ""],
        &["worker", "."],
        &["worker", "file\nname"],
    ];

    for args in invalid {
        let run = context(&repo, args);
        assert_ne!(run.code, 0, "{args:?}");
        assert!(run.stdout.is_empty(), "{args:?}: {}", run.stdout);
        assert!(!run.stderr.is_empty(), "{args:?}");
    }
}

#[test]
fn arbitrary_paths_select_context_without_embedding_file_contents() {
    let repo = fixture();
    repo.write("private.txt", "PRIVATE_FILE_CONTENT\n");
    let run = context(&repo, &["worker", "private.txt", "new-directory/future.rs"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stdout.contains("PRIVATE_FILE_CONTENT"));
    assert!(!run.stdout.contains("## Source: private.txt"));
}

#[test]
fn route_validation_checks_documents_outside_the_selected_area() {
    let repo = fixture();
    let valid = command(&repo, &["check-agent-context"]);
    assert_eq!(valid.code, 0, "{}", valid.stderr);
    std::fs::remove_file(repo.dir.join("docs/usage/nix.md")).unwrap();
    assert_eq!(context(&repo, &["worker", "--area", "general"]).code, 0);
    let run = command(&repo, &["check-agent-context"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("docs/usage/nix.md"));
}

#[test]
fn native_entrypoints_must_target_the_shared_contract() {
    let repo = fixture();
    repo.write("AGENTS.md", "Missing shared rules link.\n");
    let entry = command(&repo, &["check-agent-context"]);
    assert_ne!(entry.code, 0);
    assert!(entry.stderr.contains("AGENTS.md must link"));
    repo.write("AGENTS.md", "[Shared rules](docs/agents/SHARED.md)\n");
    repo.write("CLAUDE.md", "@other.md\n");
    let claude = command(&repo, &["check-agent-context"]);
    assert_ne!(claude.code, 0);
    assert!(claude.stderr.contains("CLAUDE.md must import"));
    repo.write("CLAUDE.md", "@AGENTS.md\n");
    repo.write(".github/copilot-instructions.md", "[Contract](AGENTS.md)\n");
    let copilot = command(&repo, &["check-agent-context"]);
    assert_ne!(copilot.code, 0);
    assert!(copilot.stderr.contains("copilot-instructions.md must link"));
}

#[test]
fn dedicated_validation_rejects_repositories_without_policy_files() {
    let repo = Repo::new("test/missing-agent-policy", "missing-agent-policy");
    let run = command(&repo, &["check-agent-context"]);
    assert_ne!(run.code, 0);
    assert!(run.stdout.is_empty());
    assert!(run.stderr.contains("required document AGENTS.md"));
}

#[test]
fn explain_reports_fingerprints_and_unmatched_scopes_without_bodies() {
    let repo = fixture();
    let run = context(
        &repo,
        &["lead", "--explain", "packages/file-manager", "future/path"],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("Unmatched path future/path"));
    assert!(run.stdout.contains("docs/contracts/files.md:"));
    assert!(run.stdout.contains("sha256 "));
    assert!(run.stdout.contains("reasons: path packages/file-manager"));
    assert!(!run.stdout.contains("BODY:"));
    assert!(!run.stdout.contains("WORKER_POLICY_UNIQUE"));
    assert_ne!(
        context(&repo, &["lead", "--explain", "--list", "--area", "ui"]).code,
        0
    );
}

#[test]
fn workspace_components_must_have_a_route_or_explicit_general_classification() {
    let repo = fixture();
    repo.write("libs/platform/os/Cargo.toml", "[package]\n");
    assert_eq!(command(&repo, &["check-agent-context"]).code, 0);
    repo.write("libs/platform/new-component/Cargo.toml", "[package]\n");
    let run = command(&repo, &["check-agent-context"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("unclassified workspace component"));
}
