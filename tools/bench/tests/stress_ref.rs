//! Black-box CLI contracts for immutable, isolated stress runs and saved evidence.

#[path = "stress_ref/batch.rs"]
mod batch;
#[path = "stress_ref/cached.rs"]
mod cached;
#[path = "stress_ref/cargo.rs"]
mod cargo;
#[path = "stress_ref/evidence.rs"]
mod evidence;
#[path = "stress_ref/failures.rs"]
mod failures;
#[path = "stress_ref/fixture.rs"]
mod fixture;
#[path = "stress_ref/recipe.rs"]
mod recipe;

use evidence::{
    assert_call, assert_identity, assert_run_files, assert_status, assert_zip, manifest,
};
use fixture::{Fixture, assert_success, git_at, path_text, write};
use std::fs;
use stilra_tool_common::json::Json;

#[test]
fn remote_slash_branch_pins_one_revision_across_default_runs() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    let args = ["--windows", "7", "--rounds", "1", "--no-perf"];
    let output = fixture
        .command(&[
            "topic/stress",
            "--",
            "--windows",
            "7",
            "--rounds",
            "1",
            "--no-perf",
        ])
        .env("STRESS_REF_MOVE_ORIGIN", "1")
        .output()
        .unwrap();
    assert_success(&output);
    assert_eq!(fixture.call_count(), 3);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    assert_identity(&found, "topic/stress", &fixture.remote_revision, 3);
    assert_eq!(found.get("runs").items().len(), 3);
    assert_eq!(found.get("error"), &Json::Null);
    let recorded: Vec<_> = found
        .get("workload")
        .get("args")
        .items()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    assert_eq!(recorded, args);
    for index in 1..=3 {
        assert_call(&fixture, index, &fixture.remote_revision, &args);
        assert_eq!(fixture.call_text(index, "source"), "remote source\n");
        assert_eq!(fixture.call_text(index, "cwd"), fixture.call_text(1, "cwd"));
        assert_status(&found, index, 0);
        assert_run_files(&fixture, &artifact, index);
    }
    assert_eq!(
        git_at(&fixture.origin, &["rev-parse", "refs/heads/topic/stress"]),
        fixture.advanced_revision
    );
    assert_eq!(fixture.snapshot(), before);
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn explicit_origin_branch_resolves_the_remote_tip() {
    let fixture = Fixture::new();
    let output = fixture.run(&["origin/topic/stress", "--runs", "1"]);
    assert_success(&output);
    let artifact = fixture.artifact();
    assert_identity(
        &manifest(&artifact),
        "origin/topic/stress",
        &fixture.remote_revision,
        1,
    );
    assert_call(&fixture, 1, &fixture.remote_revision, &[]);
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

fn works_without_origin(fixture: &Fixture, reference: &str, expected: &str) {
    fixture.git(&["remote", "remove", "origin"]);
    let before = fixture.snapshot();
    let output = fixture.run(&[reference, "--runs", "1"]);
    assert_success(&output);
    let artifact = fixture.artifact();
    assert_identity(&manifest(&artifact), reference, expected, 1);
    assert_call(fixture, 1, expected, &[]);
    assert_eq!(fixture.snapshot(), before);
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn local_head_works_without_origin() {
    let fixture = Fixture::new();
    works_without_origin(&fixture, "HEAD", &fixture.local_revision);
}

#[test]
fn a_full_branch_ref_works_without_origin() {
    let fixture = Fixture::new();
    works_without_origin(&fixture, "refs/heads/caller", &fixture.local_revision);
}

#[test]
fn a_tag_ref_works_without_origin() {
    let fixture = Fixture::new();
    works_without_origin(&fixture, "refs/tags/local-tag", &fixture.remote_revision);
}

#[test]
fn a_full_commit_id_works_without_origin() {
    let fixture = Fixture::new();
    works_without_origin(&fixture, &fixture.remote_revision, &fixture.remote_revision);
}

#[test]
fn a_short_commit_id_works_without_origin() {
    let fixture = Fixture::new();
    works_without_origin(
        &fixture,
        &fixture.remote_revision[..12],
        &fixture.remote_revision,
    );
}

#[test]
fn dirty_caller_and_unrelated_worktree_keep_their_contents() {
    let fixture = Fixture::new();
    fixture.write("README.md", "staged caller content\n");
    fixture.git(&["add", "README.md"]);
    fixture.write("README.md", "unstaged caller content\n");
    fixture.write("untracked file.txt", "untracked caller content\n");
    let preserved = [
        (".git/FETCH_HEAD", "caller fetch state\n"),
        (".target/stress/pre-existing/report.txt", "earlier result\n"),
        (
            ".target/stress-worktrees/unrelated/keep",
            "unrelated folder\n",
        ),
        (".target/release/stilra-wm", "caller binary\n"),
    ];
    for (path, body) in preserved {
        fixture.write(path, body);
    }
    let other = fixture.root.join("unrelated worktree");
    fixture.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        path_text(&other),
        "HEAD",
    ]);
    write(&other.join("README.md"), "unrelated dirty checkout\n");
    write(&other.join("untracked.txt"), "unrelated untracked file\n");
    let other_before = git_at(&other, &["status", "--porcelain=v1"]);
    let before = fixture.snapshot();
    let output = fixture.run(&["topic/stress", "--runs", "1"]);
    assert_success(&output);
    assert_eq!(fixture.snapshot(), before);
    assert_eq!(git_at(&other, &["status", "--porcelain=v1"]), other_before);
    for (path, body) in preserved {
        assert_eq!(fs::read_to_string(fixture.repo.join(path)).unwrap(), body);
    }
    assert_eq!(
        fs::read_to_string(other.join("README.md")).unwrap(),
        "unrelated dirty checkout\n"
    );
    assert_eq!(
        fs::read_to_string(other.join("untracked.txt")).unwrap(),
        "unrelated untracked file\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("external target/keep")).unwrap(),
        "external build\n"
    );
    assert_call(&fixture, 1, &fixture.remote_revision, &[]);
    assert_zip(&fixture.artifact(), &output);
    fixture.assert_cleaned_worktrees();
}
