//! Failure paths still save diagnostic evidence and reject unsafe arguments early.

use super::evidence::{assert_identity, assert_run_files, assert_status, assert_zip, manifest};
use super::fixture::{Fixture, write};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use stilra_tool_common::json::Json;

#[test]
fn failed_workload_stops_remaining_runs_and_keeps_all_attempted_diagnostics() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    let output = fixture
        .command(&["HEAD", "--runs", "4"])
        .env("STRESS_REF_FAIL_RUN", "2")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fixture.call_count(), 2);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    assert_identity(&found, "HEAD", &fixture.local_revision, 4);
    assert_eq!(found.get("runs").items().len(), 2);
    assert_status(&found, 1, 0);
    assert_status(&found, 2, 23);
    assert_ne!(found.get("error"), &Json::Null);
    assert_run_files(&fixture, &artifact, 1);
    assert_run_files(&fixture, &artifact, 2);
    assert_eq!(
        fs::read_to_string(artifact.join("run-002/captures/failure.txt")).unwrap(),
        "failed run 2 diagnostics\n"
    );
    assert!(!artifact.join("run-003").exists());
    assert!(!artifact.join("run-004").exists());
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(diagnostics.contains("stress workload failed in run 2"));
    assert!(diagnostics.contains("harness-last-2"));
    assert!(!diagnostics.contains("harness-first-2"));
    assert_eq!(fixture.snapshot(), before);
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn failed_builds_are_archived_without_reusing_previous_harness_evidence() {
    for failure in [1, 2] {
        let fixture = Fixture::new();
        let before = fixture.snapshot();
        let output = fixture
            .command(&["HEAD", "--runs", "3"])
            .env("STRESS_REF_FAIL_BUILD", failure.to_string())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(fixture.call_count(), failure);
        let artifact = fixture.artifact();
        let found = manifest(&artifact);
        assert_identity(&found, "HEAD", &fixture.local_revision, 3);
        assert_eq!(found.get("runs").items().len(), failure);
        let run = &found.get("runs").items()[failure - 1];
        assert_eq!(run.get("exit_code").as_f64(), Some(43.0));
        assert_eq!(run.get("success").as_bool(), Some(false));
        assert_eq!(run.get("harness_log"), &Json::Null);
        assert_eq!(run.get("captures"), &Json::Null);
        assert_ne!(found.get("error"), &Json::Null);
        let failed = artifact.join(format!("run-{failure:03}"));
        let console = fs::read_to_string(failed.join("console.log")).unwrap();
        assert!(console.contains("build failed before producing captures"));
        assert!(!failed.join("bench-stress.log").exists());
        assert!(!failed.join("captures").exists());
        assert!(!artifact.join(format!("run-{:03}", failure + 1)).exists());
        for index in 1..failure {
            assert_status(&found, index, 0);
            assert_run_files(&fixture, &artifact, index);
        }
        assert_eq!(fixture.snapshot(), before);
        assert_zip(&artifact, &output);
        fixture.assert_cleaned_worktrees();
    }
}

#[test]
fn invalid_arguments_have_no_git_worktree_build_or_artifact_side_effects() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    let invalid: &[&[&str]] = &[
        &[],
        &["--runs", "1"],
        &["HEAD", "--runs"],
        &["HEAD", "--runs", "0"],
        &["HEAD", "--runs", "-1"],
        &["HEAD", "--runs", "many"],
        &["HEAD", "--runs", "999999999999999999999999"],
        &["HEAD", "--unknown"],
        &["HEAD", "--out", "elsewhere"],
        &["HEAD", "--", "--out", "elsewhere"],
        &["HEAD", "--", "--out=elsewhere"],
        &["HEAD", "--", "--windows", "3", "--out", "elsewhere"],
    ];
    for args in invalid {
        let output = fixture.run(args);
        assert!(!output.status.success(), "accepted {args:?}");
        assert_eq!(fixture.call_count(), 0, "built for {args:?}");
        assert!(
            !fixture.repo.join(".target").exists(),
            "created output for {args:?}"
        );
        assert!(!fixture.repo.join("elsewhere").exists());
        assert_eq!(
            fixture.snapshot(),
            before,
            "changed repository for {args:?}"
        );
    }
}

#[test]
fn missing_origin_branch_does_not_fall_back_to_a_local_branch() {
    let fixture = Fixture::new();
    fixture.git(&["branch", "local-only"]);
    let before = fixture.snapshot();
    let output = fixture.run(&["local-only", "--runs", "1"]);
    assert!(!output.status.success());
    assert_eq!(fixture.call_count(), 0);
    assert_eq!(fixture.snapshot(), before);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    assert_eq!(found.get("requested_ref").as_str(), Some("local-only"));
    assert_eq!(found.get("resolved_revision"), &Json::Null);
    assert!(found.get("runs").items().is_empty());
    assert_ne!(found.get("error"), &Json::Null);
    let setup = fs::read_to_string(artifact.join("setup.log")).unwrap();
    assert!(setup.contains("local-only"));
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn archive_failure_retains_the_worktree_and_copied_evidence() {
    let fixture = Fixture::new();
    fixture.link_tool("python3", env!("CARGO_BIN_EXE_bench-fixture-fail-archive"));
    let output = fixture.run(&["HEAD", "--runs", "1"]);
    assert!(!output.status.success());
    assert_eq!(fixture.call_count(), 1);
    let artifact = fixture.artifact();
    assert_identity(&manifest(&artifact), "HEAD", &fixture.local_revision, 1);
    assert_run_files(&fixture, &artifact, 1);
    let cwd = fixture.call_text(1, "cwd");
    assert!(Path::new(cwd.trim()).is_dir());
    assert_eq!(
        fixture.git(&["for-each-ref", "--format=%(refname)", "refs/stilra"]),
        ""
    );
    let reported = String::from_utf8_lossy(&output.stderr);
    assert!(reported.contains("archive"), "{reported}");
}

#[test]
fn preexisting_output_symlinks_are_rejected_without_touching_their_targets() {
    for location in [".target", ".target/stress", ".target/stress-worktrees"] {
        let fixture = Fixture::new();
        let link = fixture.repo.join(location);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let external = fixture.root.join("external target");
        symlink(&external, &link).unwrap();
        let before = fixture.snapshot();
        let output = fixture.run(&["HEAD", "--runs", "1"]);
        assert!(!output.status.success(), "followed {location}");
        assert_eq!(fixture.call_count(), 0);
        assert_eq!(fixture.snapshot(), before);
        assert_eq!(fs::read_link(link).unwrap(), external);
        assert_eq!(
            fs::read_to_string(external.join("keep")).unwrap(),
            "external build\n"
        );
        assert_eq!(fs::read_dir(external).unwrap().count(), 1);
    }
}

#[test]
fn tracked_target_symlink_cannot_clear_logs_outside_the_owned_worktree() {
    let fixture = Fixture::new();
    let external = fixture.root.join("external target");
    let diagnostic = external.join("logs/bench-stress.log");
    write(&diagnostic, "external diagnostic\n");
    let target = fixture.repo.join(".target");
    symlink(&external, &target).unwrap();
    fixture.git(&["add", "--force", ".target"]);
    fixture.git(&["commit", "-q", "-m", "tracked target symlink"]);
    let revision = fixture.git(&["rev-parse", "HEAD"]);
    fs::remove_file(&target).unwrap();
    fs::create_dir(target).unwrap();
    let before = fixture.snapshot();
    let output = fixture.run(&["HEAD", "--runs", "1"]);
    assert!(!output.status.success());
    assert_eq!(fixture.call_count(), 0);
    assert_eq!(
        fs::read_to_string(diagnostic).unwrap(),
        "external diagnostic\n"
    );
    assert_eq!(fixture.snapshot(), before);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    assert_identity(&found, "HEAD", &revision, 1);
    assert!(found.get("runs").items().is_empty());
    assert!(found.get("error").as_str().unwrap().contains(".target"));
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn an_empty_hardware_run_does_not_pass_for_a_capture() {
    let fixture = Fixture::new();
    let output = fixture
        .command(&["HEAD", "--runs", "2", "--", "--journey", "hdr"])
        .env("STRESS_REF_EMPTY_CAPTURE", "1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fixture.call_count(), 1);
    let artifact = fixture.artifact();
    let evidence = manifest(&artifact);

    let run = &evidence.get("runs").items()[0];
    assert_eq!(run.get("exit_code").as_f64(), Some(0.0));
    assert_eq!(run.get("success").as_bool(), Some(false));
    assert_eq!(run.get("failure_kind").as_str(), Some("no-metrics"));
    assert!(
        run.get("error")
            .as_str()
            .unwrap()
            .contains("no capture report")
    );
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}
