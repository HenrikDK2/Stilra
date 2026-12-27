//! Gate passes belong to the resolved branch scope, environment and current runtime inputs.

mod fixture;

use fixture::{Fixture, JOURNEY};
use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn advancing_main_changes_scope_without_changing_the_candidate_tree() {
    for changed in [false, true] {
        let fixture = Fixture::new();
        let tree = fixture.repo.git(&["rev-parse", "HEAD^{tree}"]);
        assert!(!fixture.run(changed, "0", &[]).contains("cached"));
        assert!(fixture.run(changed, "0", &[]).contains("cached"));
        assert_eq!(fixture.calls(), 1);

        fixture
            .repo
            .git(&["update-ref", "refs/heads/main", &fixture.middle]);
        assert_eq!(fixture.repo.git(&["rev-parse", "HEAD^{tree}"]), tree);
        assert!(fixture.repo.git(&["status", "--porcelain"]).is_empty());
        assert!(!fixture.run(changed, "0", &[]).contains("cached"));
        assert!(fixture.run(changed, "0", &[]).contains("cached"));
        assert_eq!(fixture.calls(), 2);
    }
}

#[test]
fn local_main_and_origin_only_routing_cannot_share_a_pass() {
    let fixture = Fixture::new();
    // Tags cannot mask either branch when computing the cache key.
    fixture.repo.git(&["tag", "main"]);
    fixture.repo.git(&["tag", "origin/main"]);
    fixture
        .repo
        .git(&["update-ref", "refs/remotes/origin/main", &fixture.base]);
    fixture.repo.git(&["update-ref", "-d", "refs/heads/main"]);
    fixture.run(false, "0", &[]);
    assert!(fixture.run(false, "0", &[]).contains("cached"));

    fixture
        .repo
        .git(&["update-ref", "refs/heads/main", &fixture.base]);
    assert!(!fixture.run(false, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn a_scope_change_during_execution_cannot_publish_the_old_pass() {
    let fixture = Fixture::new();
    fixture.repo.write(".target/main-next", &fixture.middle);
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 0);

    fixture
        .repo
        .git(&["update-ref", "refs/heads/main", &fixture.base]);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn cpu_split_changes_invalidate_an_otherwise_identical_pass() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    assert!(!fixture.run(true, "1", &[]).contains("cached"));
    assert!(fixture.run(true, "1", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn changed_runtime_tools_are_rechecked_before_recording_a_pass() {
    let fixture = Fixture::new();
    fixture.repo.write(".target/change-just", "");
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 0);

    fixture.repo.write(".target/bin/just", JOURNEY);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn unavailable_toolchain_identity_disables_pass_reuse() {
    let fixture = Fixture::new();
    fixture
        .repo
        .write(".target/bin/rustc", "#!/bin/sh\nexit 23\n");
    fs::set_permissions(
        fixture.repo.dir.join(".target/bin/rustc"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    fixture.run(true, "0", &[]);
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 0);
}

#[test]
fn explicit_uncached_runs_and_dirty_trees_still_execute_the_stage() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 1);
    assert!(!fixture.run(true, "0", &["--no-cache"]).contains("cached"));
    fixture
        .repo
        .write("packages/stilra-wm/a.rs", "uncommitted\n");
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 3);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn scope_is_snapshotted_before_planning_session_coverage() {
    let fixture = Fixture::new();
    fixture.repo.write("packages/stilra-wm/a.rs", "initial\n");
    fixture.repo.write("README.md", "candidate notes\n");
    fixture
        .repo
        .commit("documentation-only candidate against old main");
    fixture.install_git_hook();
    fixture.move_main_after_scope_reads(1);
    fixture.run(true, "0", &[]);
    assert_eq!(
        fixture.calls(),
        1,
        "new main makes session coverage necessary"
    );
    assert_eq!(
        fixture.markers(),
        0,
        "scope changed since the initial snapshot"
    );
}

#[test]
fn main_movement_after_planning_invalidates_an_existing_cache_hit() {
    let fixture = Fixture::new();
    fixture.install_git_hook();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    fixture.move_main_after_scope_reads(2);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(
        fixture.markers(),
        1,
        "the changed scope cannot publish a pass"
    );
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.calls(), 3);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
}

#[test]
fn unchanged_tree_with_a_new_embedded_revision_must_run_again() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    let tree = fixture.repo.git(&["rev-parse", "HEAD^{tree}"]);
    fixture.repo.commit("new revision with identical files");
    assert_eq!(fixture.repo.git(&["rev-parse", "HEAD^{tree}"]), tree);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn truncated_pass_record_cannot_skip_a_stage() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    let directory = fixture.repo.dir.join(".target/gate-cache");
    let entry = fs::read_dir(directory)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(entry, "0.1").unwrap();
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn malformed_runtime_tool_digests_cannot_create_a_pass() {
    let fixture = Fixture::new();
    fixture.repo.write(
        ".target/bin/sha256sum",
        "#!/bin/sh\nshift 2\nfor path do printf 'invalid  %s\\000' \"$path\"; done\n",
    );
    fs::set_permissions(
        fixture.repo.dir.join(".target/bin/sha256sum"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    fixture.run(true, "0", &[]);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 0);
}

#[test]
fn every_explicit_profile_request_produces_its_artifact() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    let profile = ".target/fixture-profile";
    for _ in 0..2 {
        let output = fixture.run_with_profile(true, "0", &[], Some(profile));
        assert!(!output.contains("cached"));
        assert_eq!(
            fs::read_to_string(fixture.repo.dir.join(profile)).unwrap(),
            "profile\n"
        );
        fs::remove_file(fixture.repo.dir.join(profile)).unwrap();
    }

    assert_eq!(fixture.calls(), 3);
    assert_eq!(fixture.markers(), 1);
}
