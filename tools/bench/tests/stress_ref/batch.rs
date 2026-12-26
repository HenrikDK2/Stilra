//! Different workloads share live Cargo output, never workload outcomes or runtime evidence.

use super::evidence::{
    assert_call, assert_run_files, assert_status, assert_timings, assert_zip, manifest,
};
use super::fixture::{Fixture, assert_success, path_text, write};
use std::fs;
use std::path::PathBuf;
use stilra_tool_common::json::Json;

pub fn file(fixture: &Fixture, contents: &str) -> PathBuf {
    let path = fixture.root.join("workloads.json");
    write(&path, contents);
    path
}

#[test]
fn batch_runs_each_workload_in_one_pinned_worktree_with_independent_evidence() {
    let fixture = Fixture::new();
    let path = file(
        &fixture,
        r#"[["--windows","1"],["--hidden-workspace","--size","a b;$x"]]"#,
    );
    let before = fixture.snapshot();
    let output = fixture.run(&["HEAD", "--runs", "2", "--workloads", path_text(&path)]);
    assert_success(&output);
    assert_eq!(fixture.call_count(), 4);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    assert_eq!(found.get("schema_version").as_f64(), Some(2.0));
    assert_eq!(found.get("requested_ref").as_str(), Some("HEAD"));
    assert_eq!(
        found.get("resolved_revision").as_str(),
        Some(fixture.local_revision.as_str())
    );
    assert_eq!(found.get("workload"), &Json::Null);
    assert_eq!(found.get("profile").as_str(), Some("release"));
    assert_eq!(found.get("runtime_umask").as_str(), Some("077"));
    assert_eq!(found.get("runs_requested").as_f64(), Some(4.0));
    assert_eq!(found.get("runs_per_workload").as_f64(), Some(2.0));
    let expected: [&[&str]; 2] = [
        &["--windows", "1"],
        &["--hidden-workspace", "--size", "a b;$x"],
    ];
    let mut phases = vec![("prepare", None, true)];
    for index in 1..=4 {
        let workload = (index - 1) / 2;
        let run = &found.get("runs").items()[index - 1];
        assert_eq!(
            run.get("workload_index").as_f64(),
            Some((workload + 1) as f64)
        );
        assert_eq!(
            run.get("workload"),
            &found.get("workloads").items()[workload]
        );
        assert_eq!(
            run.get("workload").get("recipe").as_str(),
            Some("bench-stress")
        );
        let args: Vec<_> = run
            .get("workload")
            .get("args")
            .items()
            .iter()
            .map(|arg| arg.as_str().unwrap())
            .collect();
        assert_eq!(args, expected[workload]);
        assert_call(&fixture, index, &fixture.local_revision, expected[workload]);
        assert_eq!(fixture.call_text(index, "cwd"), fixture.call_text(1, "cwd"));
        assert_eq!(
            fixture
                .call_text(index, "worktrees")
                .matches("worktree ")
                .count(),
            2
        );
        if index > 1 {
            assert_eq!(
                fixture.call_text(index, "reused-artifact").trim(),
                fixture.local_revision
            );
        }
        assert_status(&found, index, 0);
        assert_run_files(&fixture, &artifact, index);
        phases.extend([
            ("invoke", Some(index), true),
            ("verify-source", Some(index), true),
            ("collect", Some(index), true),
        ]);
    }
    phases.extend([("archive", None, true), ("cleanup", None, true)]);
    assert_timings(&artifact, &phases);
    assert!(!fixture.root.join("calls/001/reused-artifact").exists());
    assert_eq!(
        fs::read_to_string(artifact.join("setup.log"))
            .unwrap()
            .matches("git [\"worktree\", \"add\"")
            .count(),
        1
    );
    assert_eq!(fixture.snapshot(), before);
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn batch_failures_stop_later_workloads_without_inheriting_successful_logs() {
    for (key, code) in [("STRESS_REF_FAIL_RUN", 23), ("STRESS_REF_FAIL_BUILD", 43)] {
        let fixture = Fixture::new();
        let path = file(&fixture, "[[],[\"--hidden-workspace\"],[]]");
        let output = fixture
            .command(&["HEAD", "--runs", "1", "--workloads", path_text(&path)])
            .env(key, "2")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(fixture.call_count(), 2);
        let artifact = fixture.artifact();
        let found = manifest(&artifact);
        assert_eq!(found.get("state").as_str(), Some("failed"));
        assert_eq!(found.get("runs").items().len(), 2);
        assert_status(&found, 1, 0);
        assert_run_files(&fixture, &artifact, 1);
        let failed = &found.get("runs").items()[1];
        assert_eq!(failed.get("workload_index").as_f64(), Some(2.0));
        assert_eq!(failed.get("exit_code").as_f64(), Some(f64::from(code)));
        assert_eq!(failed.get("success").as_bool(), Some(false));
        if code == 43 {
            assert_eq!(failed.get("harness_log"), &Json::Null);
            assert!(!artifact.join("run-002/logs/wm.log").exists());
        } else {
            assert_run_files(&fixture, &artifact, 2);
        }
        assert!(!artifact.join("run-003").exists());
        assert_timings(
            &artifact,
            &[
                ("prepare", None, true),
                ("invoke", Some(1), true),
                ("verify-source", Some(1), true),
                ("collect", Some(1), true),
                ("invoke", Some(2), false),
                ("collect", Some(2), true),
                ("archive", None, true),
                ("cleanup", None, true),
            ],
        );
        assert_zip(&artifact, &output);
        fixture.assert_cleaned_worktrees();
    }
}

#[test]
fn source_or_revision_mutation_stops_reuse_and_cannot_report_success() {
    for mutation in ["source", "revision"] {
        let fixture = Fixture::new();
        let path = file(&fixture, "[[],[]]");
        let output = fixture
            .command(&["HEAD", "--runs", "1", "--workloads", path_text(&path)])
            .env("STRESS_REF_MUTATE", mutation)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(fixture.call_count(), 1);
        let artifact = fixture.artifact();
        let found = manifest(&artifact);
        let run = &found.get("runs").items()[0];
        assert_eq!(run.get("exit_code").as_f64(), Some(0.0));
        assert_eq!(run.get("success").as_bool(), Some(false));
        assert!(
            run.get("error")
                .as_str()
                .unwrap()
                .contains("changed the pinned source")
        );
        assert_timings(
            &artifact,
            &[
                ("prepare", None, true),
                ("invoke", Some(1), true),
                ("verify-source", Some(1), false),
                ("collect", Some(1), true),
                ("archive", None, true),
                ("cleanup", None, true),
            ],
        );
        assert_run_files(&fixture, &artifact, 1);
        assert_zip(&artifact, &output);
        fixture.assert_cleaned_worktrees();
    }
}

#[test]
fn malformed_batches_are_rejected_before_repository_or_build_side_effects() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    for invalid in [
        "",
        "{}",
        "[]",
        "[",
        "[null]",
        "[\"one\"]",
        "[[false]]",
        "[[[\"nested\"]]]",
        "[[\"--out\",\"other\"]]",
        "[[\"--out=other\"]]",
        r#"[["\u0000"]]"#,
    ] {
        let path = file(&fixture, invalid);
        assert!(
            !fixture
                .run(&["HEAD", "--workloads", path_text(&path)])
                .status
                .success(),
            "{invalid}"
        );
    }
    let path = file(&fixture, "[[],[]]");
    let overflow = usize::MAX.to_string();
    for args in [
        vec!["HEAD", "--workloads", path_text(&path), "--"],
        vec![
            "HEAD",
            "--workloads",
            path_text(&path),
            "--workloads",
            path_text(&path),
        ],
        vec!["HEAD", "--runs", &overflow, "--workloads", path_text(&path)],
        vec!["HEAD", "--workloads", "/missing-stress-workloads.json"],
    ] {
        assert!(!fixture.run(&args).status.success(), "{args:?}");
    }
    assert_eq!(fixture.call_count(), 0);
    assert!(!fixture.repo.join(".target").exists());
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn preflight_and_screening_keep_the_initial_revision_when_origin_moves() {
    let fixture = Fixture::new();
    let output = fixture
        .bench_command(
            "stress-batch",
            &[
                "topic/stress",
                "--switches",
                "demo",
                "--design",
                "ofat",
                "--replicates",
                "2",
                "--target-se",
                "0",
            ],
        )
        .env("STRESS_REF_MOVE_ORIGIN", "yes")
        .env("STRESS_REF_BATCH_METRICS", "yes")
        .env("STRESS_REF_EXPECT_PROFILE", "bench-fast")
        .output()
        .unwrap();
    assert_success(&output);
    let count = fixture.call_count();
    assert!(count > 1, "the fixture has to exercise both stages");
    for index in 1..=count {
        assert_eq!(
            fixture.call_text(index, "revision").trim(),
            fixture.remote_revision
        );
    }
}
