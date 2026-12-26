use super::*;

/// This executable's own path ends in ` (deleted)` once a refresh or build replaced it.
#[test]
fn the_tests_stage_starts_through_the_wrapper() {
    let plan = build_plan(false, false, &["lint", "shipped", "journey"]).unwrap();
    assert_eq!(
        plan,
        [("tests", vec![LINT_COMMAND[0].into(), "test-crates".into()])]
    );
}

#[test]
fn shipped_builds_are_checked_whatever_changed() {
    for narrow in [false, true] {
        let plan = build_plan(narrow, false, &[]).unwrap();
        assert!(
            plan.contains(&(
                "shipped",
                vec![LINT_COMMAND[0].into(), "check-shipped".into()]
            )),
            "{plan:?}"
        );
    }
}

#[test]
fn journey_selection() {
    assert!(journey_needed(&None));
    for path in [
        "docs/development/testing.md",
        "README.md",
        "libs/support/json/src/lib.rs",
    ] {
        assert!(!journey_needed(&Some([path.to_owned()].into())), "{path}");
    }
    for path in [
        "libs/support/journey-boot/src/main.rs",
        "libs/platform/sys/src/lib.rs",
        "packages/stilra-wm/main/src/lib.rs",
        "packages/stilra-greeter/src/main.rs",
        "packages/stilra-lock/src/main.rs",
        "packages/stilra-notifications/src/main.rs",
        "packages/stilra-panel/src/main.rs",
        "packages/stilra-files/src/main.rs",
        "packages/stilra-wallpaper/main/src/default.conf",
        "examples/panel-fixtures.rs",
        "Cargo.lock",
        "rust-toolchain.toml",
    ] {
        assert!(journey_needed(&Some([path.to_owned()].into())), "{path}");
    }
}

#[test]
fn shared_build_inputs_cannot_skip_session_journeys() {
    for path in [
        ".justfile",
        "Cargo.toml",
        "flake.nix",
        "flake.lock",
        "rust-toolchain",
        ".cargo/config.toml",
        "nix/devshell.nix",
        "tools/scripts/dev/sandbox",
        "tools/dev/src/main.rs",
        ".github/workflows/ci.yml",
        "libs/support/json/Cargo.toml",
        "libs/support/json/build.rs",
    ] {
        assert!(journey_needed(&Some([path.to_owned()].into())), "{path}");
    }
}

#[test]
fn panicked_and_failed_stages_remain_failures() {
    let panic = guarded_stage(|| panic!("fixture stage"));
    let child = guarded_stage(|| Stage {
        code: 23,
        seconds: 0.1,
        log: None,
        note: String::new(),
    });
    let independent = guarded_stage(|| Stage {
        code: 0,
        seconds: 0.1,
        log: None,
        note: String::new(),
    });
    assert!(panic.note.contains("panicked"));
    assert_eq!([panic.code, child.code, independent.code], [1, 23, 0]);
}
