//! Scope selection keeps routine tasks small and loads exact data when needed.

use super::{context, fixture};

#[test]
fn files_paths_load_design_api_and_files_behavior_without_unrelated_panel_behavior() {
    let repo = fixture();
    let run = context(
        &repo,
        &["worker", "packages/file-manager/files/src/new_view.rs"],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);

    for path in [
        "docs/development/design.md",
        "docs/development/architecture.md",
        "docs/usage/files.md",
    ] {
        assert!(run.stdout.contains(&format!("BODY:{path}")), "{path}");
    }

    assert!(!run.stdout.contains("BODY:docs/usage/panel.md"));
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
        "docs/development/documentation.md",
        "docs/development/design.md",
        "docs/development/architecture.md",
        "docs/usage/files.md",
        "docs/usage/desktop.md",
    ] {
        assert_eq!(
            run.stdout.matches(&format!("## Source: {path}\n")).count(),
            1,
            "{path}"
        );
    }

    assert!(!run.stdout.contains("BODY:docs/usage/panel.md"));
}

#[test]
fn routine_context_loads_overviews_without_full_reference_data() {
    let repo = fixture();

    for path in [
        "packages/file-manager/files/src/new_view.rs",
        "libs/platform/os/src/lib.rs",
        "tools/dev/src/ops/agent_context.rs",
        "tools/bench/src/idle.rs",
        "nix/packages.nix",
    ] {
        let run = context(&repo, &["worker", path]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.stdout.contains("BODY:docs/development/architecture.md"));
        assert!(!run.stdout.contains("## Source: docs/reference/"), "{path}");
    }
}

#[test]
fn performance_area_loads_the_short_profiling_and_troubleshooting_guides() {
    let repo = fixture();
    let run = context(&repo, &["worker", "--area", "performance"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("BODY:docs/development/profiling.md"));
    assert!(run.stdout.contains("BODY:docs/usage/troubleshooting.md"));
    assert!(!run.stdout.contains("## Source: docs/reference/"));
}

#[test]
fn data_consumers_load_their_exact_reference_without_unrelated_data() {
    let repo = fixture();
    let references = [
        "source-map.md",
        "trace.md",
        "profiler-rules.md",
        "benchmark-weights.md",
    ];

    for (path, expected) in [
        ("libs/support/trace/src/new.rs", "trace.md"),
        (
            "packages/wm/stilra-profile/src/evaluate/span_map.rs",
            "trace.md",
        ),
        (
            "packages/wm/stilra-profile/src/evaluate/thresholds.rs",
            "profiler-rules.md",
        ),
        (
            "packages/wm/stilra-profile/src/episodes/new.rs",
            "profiler-rules.md",
        ),
        (
            "packages/wm/stilra-profile/src/rules/new.rs",
            "profiler-rules.md",
        ),
        ("tools/bench/src/report/ranking.rs", "benchmark-weights.md"),
    ] {
        let run = context(&repo, &["worker", path]);
        assert_eq!(run.code, 0, "{}", run.stderr);

        for reference in references {
            assert_eq!(
                run.stdout
                    .contains(&format!("BODY:docs/reference/{reference}")),
                reference == expected,
                "{path}: {reference}"
            );
        }
    }
}

#[test]
fn explicit_reference_paths_load_the_requested_data() {
    let repo = fixture();

    for name in ["source-map", "trace", "profiler-rules", "benchmark-weights"] {
        let path = format!("docs/reference/{name}.md");
        let run = context(&repo, &["worker", &path]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert!(run.stdout.contains(&format!("BODY:{path}")), "{path}");
    }
}
