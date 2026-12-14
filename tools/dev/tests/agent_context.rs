//! CLI contracts for role isolation, scoped documentation and fail-closed loading.

mod support;

use std::process::Command;
use support::{Repo, Run};

const DOCUMENTS: &[&str] = &[
    "AGENTS.md",
    "docs/development/coding-style.md",
    "docs/architecture/component-boundaries.md",
    "docs/development/checks.md",
    "docs/architecture/architecture.md",
    "docs/architecture/architecture-layout-1.md",
    "docs/architecture/architecture-layout-2.md",
    "docs/architecture/architecture-layout-3.md",
    "docs/architecture/architecture-layout-4.md",
    "docs/architecture/design-language.md",
    "docs/architecture/app-api.md",
    "docs/behavior/behavior.md",
    "docs/behavior/behavior-files.md",
    "docs/behavior/behavior-panel.md",
    "docs/behavior/behavior-surfaces.md",
    "docs/behavior/behavior-capture.md",
    "docs/behavior/behavior-session.md",
    "docs/behavior/behavior-input.md",
    "docs/behavior/behavior-windowing.md",
    "docs/behavior/behavior-rendering.md",
    "docs/behavior/behavior-diagnostics.md",
    "docs/behavior/behavior-backends.md",
    "docs/behavior/behavior-display.md",
    "docs/behavior/behavior-config.md",
    "docs/architecture/profiler.md",
    "docs/architecture/profiler-diagnosis.md",
    "docs/architecture/benchmark-weights.md",
    "docs/architecture/trace-contract.md",
    "docs/architecture/trace-resources.md",
    "docs/architecture/trace-work.md",
    "docs/architecture/dependencies.md",
    "docs/testing/journey.md",
    "docs/testing/hardware-test.md",
    "docs/development/dev-shell.md",
    "docs/nix/nix.md",
    "docs/nix/nix-setup.md",
    "docs/nix/nix-nixos.md",
    "docs/testing/journey-nixos-vm.md",
];

fn fixture() -> Repo {
    let repo = Repo::new("test/agent-context", "agent-context");

    for path in DOCUMENTS {
        repo.write(path, &format!("# Fixture\n\nBODY:{path}\n"));
    }

    repo.write("docs/development/agents/LEAD.md", "LEAD_POLICY_UNIQUE\n");
    repo.write(
        "docs/development/agents/WORKER.md",
        "WORKER_POLICY_UNIQUE\n",
    );
    repo.write("docs/development/agent-workflow.md", "OWNER_GUIDE_UNIQUE\n");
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
        &[
            "worker",
            "docs/development/agents/LEAD.md",
            "docs/development/agent-workflow.md",
        ],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.starts_with("# Agent context: WORKER\n"));
    assert!(run.stdout.contains("WORKER_POLICY_UNIQUE"));
    assert!(!run.stdout.contains("LEAD_POLICY_UNIQUE"));
    assert!(!run.stdout.contains("OWNER_GUIDE_UNIQUE"));
    assert_eq!(run.stdout.matches("## Source: AGENTS.md\n").count(), 1);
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
fn files_paths_load_design_api_and_files_behavior_without_unrelated_panel_behavior() {
    let repo = fixture();
    let run = context(
        &repo,
        &["worker", "packages/file-manager/files/src/new_view.rs"],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);

    for path in [
        "docs/architecture/design-language.md",
        "docs/architecture/app-api.md",
        "docs/behavior/behavior-files.md",
    ] {
        assert!(run.stdout.contains(&format!("BODY:{path}")), "{path}");
    }

    assert!(!run.stdout.contains("BODY:docs/behavior/behavior-panel.md"));
}

#[test]
fn overlapping_ui_areas_and_files_paths_emit_each_scoped_document_once() {
    let repo = fixture();
    let run = context(
        &repo,
        &[
            "worker",
            "--area",
            "ui",
            "libs/toolkit/ui",
            "./packages/file-manager/files",
            "--area",
            "ui",
        ],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);

    for path in [
        "AGENTS.md",
        "docs/architecture/design-language.md",
        "docs/architecture/app-api.md",
        "docs/behavior/behavior-files.md",
        "docs/behavior/behavior.md",
    ] {
        assert_eq!(
            run.stdout.matches(&format!("## Source: {path}\n")).count(),
            1,
            "{path}"
        );
    }

    assert!(!run.stdout.contains("BODY:docs/behavior/behavior-panel.md"));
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
    std::fs::remove_file(repo.dir.join("docs/behavior/behavior-files.md")).unwrap();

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
        assert!(run.stderr.contains("docs/behavior/behavior-files.md"));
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
    std::fs::remove_file(repo.dir.join("docs/nix/nix-nixos.md")).unwrap();
    assert_eq!(context(&repo, &["worker", "--area", "general"]).code, 0);
    let run = command(&repo, &["check-agent-context"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("docs/nix/nix-nixos.md"));
}

#[test]
fn native_entrypoints_must_target_the_shared_contract() {
    let repo = fixture();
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
fn performance_context_loads_diagnosis_and_reserves_trace_docs_for_trace_paths() {
    let repo = fixture();

    for args in [
        vec!["worker", "--area", "performance"],
        vec!["worker", "tools/bench/src/idle.rs"],
    ] {
        let run = context(&repo, &args);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(
            run.stdout
                .contains("BODY:docs/architecture/profiler-diagnosis.md")
        );
        for path in [
            "docs/architecture/trace-contract.md",
            "docs/architecture/trace-resources.md",
            "docs/architecture/trace-work.md",
        ] {
            assert!(!run.stdout.contains(&format!("## Source: {path}\n")));
        }
    }

    let traced = context(&repo, &["worker", "libs/support/trace/src/new.rs"]);
    assert_eq!(traced.code, 0, "{}", traced.stderr);

    for path in [
        "docs/architecture/trace-contract.md",
        "docs/architecture/trace-resources.md",
        "docs/architecture/trace-work.md",
    ] {
        assert!(traced.stdout.contains(&format!("BODY:{path}")), "{path}");
    }
}
