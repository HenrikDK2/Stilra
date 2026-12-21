//! Real Cargo confirms that the seed retains useful artifacts without importing stale inputs.

use crate::seed_support::{CHANGED, Fixture, PLAIN, marker, units, write};

#[test]
fn identical_inputs_reuse_every_build_and_check_unit() {
    let fixture = Fixture::new(PLAIN);
    fixture.cargo(&fixture.primary, "build", "dev");
    fixture.cargo(&fixture.primary, "check", "dev");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    fixture.seed(&local);

    // One profile serves builds, tests and Clippy: the worktree needs all of its units.
    let donated = units(&fixture.primary);
    assert_eq!(donated.len(), 2, "{donated:?}");
    assert_eq!(units(&local), donated);
    assert_eq!(marker(&local).0, fixture.head(&local));
    assert!(fixture.cargo(&local, "build", "dev"));
    assert_eq!(fixture.output(&local), "11");
    assert!(fixture.cargo(&local, "check", "dev"));
}

#[test]
fn dirty_source_is_rebuilt_without_claiming_completed_preparation() {
    let fixture = Fixture::new(PLAIN);
    fixture.cargo(&fixture.primary, "build", "dev");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    write(&local, "crates/probe/src/main.rs", CHANGED);
    fixture.seed(&local);

    assert!(!local.join(".target/.seed-head").exists());
    assert!(!fixture.cargo(&local, "build", "dev"));
    assert_eq!(fixture.output(&local), "99");
}

#[test]
fn embedded_manifest_directory_is_rebuilt_for_the_receiver() {
    let fixture = Fixture::new("fn main() { println!(\"{}\", env!(\"CARGO_MANIFEST_DIR\")); }\n");
    fixture.cargo(&fixture.primary, "build", "dev");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    fixture.seed(&local);

    assert!(!local.join(".target/.seed-head").exists());
    assert!(!fixture.cargo(&local, "build", "dev"));
    assert_eq!(
        fixture.output(&local),
        local.join("crates/probe").to_string_lossy()
    );
}

#[test]
fn untracked_compiler_inputs_are_compared_between_worktrees() {
    let fixture =
        Fixture::new("fn main() { println!(\"{}\", include_str!(\"payload.txt\").trim()); }\n");
    write(
        &fixture.primary,
        "crates/probe/src/payload.txt",
        "donor input\n",
    );
    fixture.cargo(&fixture.primary, "build", "dev");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    write(&local, "crates/probe/src/payload.txt", "receiver input\n");
    fixture.seed(&local);

    assert!(!local.join(".target/.seed-head").exists());
    assert!(!fixture.cargo(&local, "build", "dev"));
    assert_eq!(fixture.output(&local), "receiver input");
}

#[test]
fn assets_outside_the_workspace_are_not_rebased() {
    let fixture = Fixture::new(PLAIN);
    write(fixture.root.path(), "shared-asset", "external input\n");
    let source = format!(
        "fn main() {{ println!(\"{{}}\", include_str!({:?}).trim()); }}\n",
        fixture.root.join("shared-asset")
    );
    fixture.commit_source(&fixture.primary, &source);
    fixture.cargo(&fixture.primary, "build", "dev");
    let local = fixture.worktree("local", &fixture.head(&fixture.primary));
    fixture.seed(&local);

    assert!(!local.join(".target/.seed-head").exists());
    assert!(!fixture.cargo(&local, "build", "dev"));
    assert_eq!(fixture.output(&local), "external input");
}
