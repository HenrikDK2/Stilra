use super::{Allowlist, entries};

const SLEEPS: Allowlist = Allowlist {
    list: "sleeps",
    pattern: "sleep",
    needles: &["sleep"],
    exempt: &[],
    rule: "sleep",
    problem: "sleeps",
    fix: "wait",
    stale: "no longer sleeps",
};

#[test]
fn unlisted_and_stale_files_are_both_reported() {
    let listed = entries("# reviewed\n\n  kept.rs\ngone.rs\n");
    let found = entries("kept.rs\nnew.rs\n");

    assert_eq!(
        SLEEPS.issues(&found, &listed),
        [
            "new.rs:1 sleep: sleeps. Fix: wait (docs/development/architecture.md#contracts)",
            "gone.rs: no longer sleeps; remove it from sleeps",
        ]
    );
    assert!(SLEEPS.issues(&found, &found).is_empty());
}
