//! Real Cargo validates live same-worktree artifacts; damaged executables cannot become passes.

use super::batch::file;
use super::evidence::{assert_zip, manifest};
use super::fixture::{Fixture, assert_success, path_text};
use stilra_tool_common::json::Json;

fn crate_source(fixture: &Fixture) {
    fixture.write("Cargo.toml", "[package]\nname = \"stress-fixture\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[features]\nextra = []\n[workspace]\n");
    fixture.write(
        "Cargo.lock",
        "version = 4\n[[package]]\nname = \"stress-fixture\"\nversion = \"0.0.0\"\n",
    );
    fixture.write("build.rs", r#"
fn main() {
    println!("cargo:rerun-if-env-changed=STRESS_BUILD_VALUE");
    println!("cargo:rerun-if-changed=.target/build-input");
    println!("cargo:rustc-check-cfg=cfg(stress_fixture_flag)");
    println!("cargo:rustc-env=BUILT_VALUE={}", std::env::var("STRESS_BUILD_VALUE").unwrap());
    println!("cargo:rustc-env=INPUT_VALUE={}", std::fs::read_to_string(".target/build-input").unwrap());
}
"#);
    fixture.write(
        "src/main.rs",
        r#"
fn main() {
    println!("{}:{}:{}:{}", env!("BUILT_VALUE"), cfg!(feature = "extra"),
             cfg!(stress_fixture_flag), env!("INPUT_VALUE"));
}
"#,
    );
    fixture.git(&["add", "-A"]);
    fixture.git(&["commit", "-q", "-m", "real Cargo fixture"]);
}

fn fresh(fixture: &Fixture, index: usize) -> bool {
    fixture
        .call_text(index, "cargo.jsonl")
        .lines()
        .map(|line| Json::parse(line).unwrap())
        .find(|row| {
            row.get("reason").as_str() == Some("compiler-artifact")
                && row.get("target").get("name").as_str() == Some("stress-fixture")
        })
        .unwrap()
        .get("fresh")
        .as_bool()
        .unwrap()
}

/// Two runs on one cache; the case changes something before the second, which must print `expected`.
fn second_run(case: &str, expected: &str) {
    let fixture = Fixture::new();
    crate_source(&fixture);
    let path = file(&fixture, "[[],[\"--hidden-workspace\"]]");
    let output = fixture
        .command(&["HEAD", "--runs", "1", "--workloads", path_text(&path)])
        .env("STRESS_REF_CARGO_CASE", case)
        .output()
        .unwrap();
    assert_success(&output);
    assert_eq!(fixture.call_count(), 2);
    assert_eq!(
        fixture.call_text(1, "cargo-output").trim(),
        "initial:false:false:initial"
    );
    assert_eq!(
        fixture.call_text(2, "cargo-output").trim(),
        expected,
        "{case}"
    );
    assert!(!fresh(&fixture, 1));
    if case != "missing" {
        assert_eq!(fresh(&fixture, 2), case == "warm", "{case}");
    }
    assert_zip(&fixture.artifact(), &output);
    fixture.assert_cleaned_worktrees();
}

#[test]
fn warm_cargo_reuses_an_unchanged_build() {
    second_run("warm", "initial:false:false:initial");
}

#[test]
fn warm_cargo_revalidates_the_environment() {
    second_run("environment", "changed:false:false:initial");
}

#[test]
fn warm_cargo_revalidates_flags() {
    second_run("flags", "initial:false:true:initial");
}

#[test]
fn warm_cargo_revalidates_features() {
    second_run("features", "initial:true:false:initial");
}

#[test]
fn warm_cargo_revalidates_build_inputs() {
    second_run("build-input", "initial:false:false:changed");
}

#[test]
fn warm_cargo_rebuilds_missing_artifacts() {
    second_run("missing", "initial:false:false:initial");
}

#[test]
fn corrupt_warm_executable_must_rebuild_or_fail_the_workload() {
    let fixture = Fixture::new();
    crate_source(&fixture);
    let path = file(&fixture, "[[],[]]");
    let output = fixture
        .command(&["HEAD", "--runs", "1", "--workloads", path_text(&path)])
        .env("STRESS_REF_CARGO_CASE", "corrupt")
        .output()
        .unwrap();
    assert_eq!(fixture.call_count(), 2);
    let artifact = fixture.artifact();
    let found = manifest(&artifact);
    let run = &found.get("runs").items()[1];
    if output.status.success() {
        assert_eq!(
            fixture.call_text(2, "cargo-output").trim(),
            "initial:false:false:initial"
        );
        assert!(!fresh(&fixture, 2));
        assert_eq!(run.get("success").as_bool(), Some(true));
    } else {
        assert_eq!(run.get("success").as_bool(), Some(false));
        assert_eq!(found.get("state").as_str(), Some("failed"));
        assert_ne!(found.get("error"), &Json::Null);
        assert_eq!(run.get("captures"), &Json::Null);
    }
    assert_zip(&artifact, &output);
    fixture.assert_cleaned_worktrees();
}
