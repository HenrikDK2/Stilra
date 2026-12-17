//! Preparation markers describe completed work; contention keeps the next attempt eligible.

#[path = "seed_cases/inputs.rs"]
mod inputs;
mod seed_support;

use seed_support::{CHANGED, Fixture, PLAIN, marker, stale_marker, write};
use std::fs;
use std::os::unix::fs::symlink;

#[test]
fn private_targets_and_primary_checkouts_are_not_seeded() {
    let fixture = Fixture::new(PLAIN);
    fixture.cargo(&fixture.primary, "build", "flow");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    let seed = |root: &std::path::Path, setting: Option<(&str, &str)>| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_stilra-launch"));
        command.arg("seed-target").current_dir(root);

        for name in [
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_TARGET_DIR",
            "CARGO_BUILD_BUILD_DIR",
            "WM_COLD_TARGET",
        ] {
            command.env_remove(name);
        }

        if let Some((name, value)) = setting {
            command.env(name, value);
        }

        assert!(command.status().unwrap().success());
    };

    for name in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ] {
        seed(&local, Some((name, "private")));
        seed(&local, Some((name, "")));
        assert!(!local.join(".target").exists(), "{name}");
    }

    seed(&fixture.primary, None);
    assert!(!fixture.primary.join(".target/.seed-head").exists());
}

#[test]
fn busy_local_cargo_preserves_completion_and_retries() {
    let fixture = Fixture::new(PLAIN);
    let (local, _) = fixture.ready_worktrees();
    fixture.cargo(&fixture.primary, "check", "dev");
    stale_marker(&local, b"previous revision\n");
    let before = marker(&local);
    let retained = ".target/flow/build/local-only";
    write(&local, retained, "existing cache");

    fixture.seed_locked(&local, &local.join(".target/flow/.cargo-build-lock"));
    assert_eq!(marker(&local), before);
    assert!(local.join(retained).is_file());
    assert!(!local.join(".target/debug").exists());

    fixture.seed(&local);
    assert_eq!(
        marker(&local),
        (fixture.head(&local), fixture.head_time(&local))
    );
    assert!(!local.join(retained).exists());
    assert!(fixture.cargo(&local, "build", "flow"));
}

#[test]
fn busy_donor_preserves_legacy_stamp_until_successful_retry() {
    let fixture = Fixture::new(PLAIN);
    let (local, donor) = fixture.ready_worktrees();
    stale_marker(&local, b"");
    let before = marker(&local);
    write(&local, ".target/flow/build/local-only", "existing cache");

    fixture.seed_locked(&local, &donor.join(".target/flow/.cargo-build-lock"));
    assert_eq!(marker(&local), before);
    assert!(local.join(".target/flow/build/local-only").is_file());

    fixture.seed(&local);
    assert_eq!(
        marker(&local),
        (fixture.head(&local), fixture.head_time(&local))
    );
    assert!(!local.join(".target/flow/build/local-only").exists());
}

#[test]
fn git_revision_changes_invalidate_an_unchanged_head_file_timestamp() {
    let fixture = Fixture::new(PLAIN);
    fixture.cargo(&fixture.primary, "build", "flow");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    fixture.seed(&local);
    assert!(fixture.cargo(&local, "build", "flow"));
    let before = marker(&local);
    let head_time = fixture.head_time(&local);
    fixture.commit_source(&local, CHANGED);
    assert_eq!(fixture.head_time(&local), head_time);
    assert_ne!(fixture.head(&local), before.0);

    // No suitable donor is a skipped attempt, not a completed revision upgrade.
    fixture.seed(&local);
    assert_eq!(marker(&local), before);
    let donor = fixture.worktree("new-donor", &fixture.head(&local));
    fixture.cargo(&donor, "build", "flow");
    fixture.seed(&local);
    assert_eq!(marker(&local), (fixture.head(&local), head_time));
    assert!(fixture.cargo(&local, "build", "flow"));
    assert_eq!(fixture.output(&local), "99");

    write(
        &local,
        ".target/flow/build/local-only",
        "retain on completed revision",
    );
    fixture.seed(&local);
    assert!(local.join(".target/flow/build/local-only").is_file());
}

#[test]
fn rejected_donor_copy_preserves_existing_cache_and_completion() {
    let fixture = Fixture::new(PLAIN);
    let (local, donor) = fixture.ready_worktrees();
    stale_marker(&local, b"previous revision\n");
    let before = marker(&local);
    write(&local, ".target/flow/build/local-only", "existing cache");
    let link = donor.join(".target/flow/build/unsupported-link");
    symlink(donor.join("Cargo.toml"), &link).unwrap();

    fixture.seed(&local);
    assert_eq!(marker(&local), before);
    assert!(local.join(".target/flow/build/local-only").is_file());
    fs::remove_file(link).unwrap();
    fixture.seed(&local);
    assert_eq!(marker(&local).0, fixture.head(&local));
    assert!(!local.join(".target/flow/build/local-only").exists());
}

#[test]
fn partially_seeded_profiles_can_finish_after_the_donor_unlocks() {
    for busy in ["flow", "debug"] {
        let fixture = Fixture::new(PLAIN);
        fixture.cargo(&fixture.primary, "build", "flow");
        fixture.cargo(&fixture.primary, "check", "dev");
        let local = fixture.worktree("local", &fixture.head(&fixture.primary));

        fixture.seed_locked(
            &local,
            &fixture
                .primary
                .join(format!(".target/{busy}/.cargo-build-lock")),
        );
        assert!(!local.join(".target/.seed-head").exists());
        let ready = if busy == "flow" { "debug" } else { "flow" };
        let retained = format!(".target/{ready}/build/already-copied");
        write(&local, &retained, "do not recopy completed profile");

        fixture.seed(&local);
        assert_eq!(marker(&local).0, fixture.head(&local));
        assert!(local.join(retained).is_file());
        assert!(fixture.cargo(&local, "build", "flow"));
        assert!(fixture.cargo(&local, "check", "dev"));
    }
}
