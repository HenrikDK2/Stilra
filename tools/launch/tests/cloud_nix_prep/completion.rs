//! Completion manifests and warm reuse; real Nix is not required or timed.

use crate::support::{
    Action, PreparationCase, path_a, path_b, path_source, sorted, strings, to_owned,
};
use stilra_tool_common::json::Json;

fn all_paths() -> Vec<String> {
    sorted(vec![path_a(), path_b(), path_source()])
}

fn version(case: &PreparationCase) -> Option<f64> {
    case.manifest().get("version").as_f64()
}

#[test]
fn manifest_tracks_every_locked_and_prepared_path() {
    let case = PreparationCase::new();
    case.success(Action::Main);
    let record = case.manifest();
    assert_eq!(record.get("version").as_f64(), Some(2.0));
    assert_eq!(
        record.get("key").as_str(),
        Some(case.success(Action::Key).as_str())
    );
    assert_eq!(strings(record.get("paths")), all_paths());
}

#[test]
fn warm_reuse_is_one_batched_validity_command() {
    let case = PreparationCase::new();
    case.success(Action::Main);
    let before = case.events().len();
    case.success(Action::Main);
    let mut expected = to_owned(&["nix-store", "--check-validity"]);
    expected.extend(all_paths());
    let calls: Vec<Vec<String>> = case.events()[before..].iter().map(strings).collect();
    assert_eq!(calls, vec![expected]);
}

#[test]
fn missing_second_locked_input_is_repaired() {
    let case = PreparationCase::new();
    case.success(Action::Main);
    case.remove_store_path(&path_b());
    case.success(Action::Main);
    case.assert_store_path(&path_b());
    assert!(case.manifest_paths().contains(&path_source()));
}

#[test]
fn missing_prepared_source_is_repaired() {
    let case = PreparationCase::new();
    case.success(Action::Main);
    case.remove_store_path(&path_source());
    case.success(Action::Main);
    case.assert_store_path(&path_source());
}

#[test]
fn initially_realized_source_is_recorded_and_repaired_after_removal() {
    let case = PreparationCase::new();
    case.add_store_path(&path_source());
    case.success(Action::Main);
    let recorded = case.manifest_paths().contains(&path_source());
    case.remove_store_path(&path_source());
    case.success(Action::Main);
    case.assert_store_path(&path_source());
    assert!(recorded);
    let queries: Vec<Vec<String>> = case
        .events()
        .iter()
        .map(strings)
        .filter(|event| event.starts_with(&to_owned(&["nix", "derivation", "show"])))
        .collect();
    let mut expected = to_owned(&["nix", "derivation", "show", "--recursive"]);
    expected.push(format!(
        "{}#devShells.x86_64-linux.default",
        case.case.root.path().display()
    ));
    assert_eq!(queries, vec![expected.clone(), expected]);
}

#[test]
fn legacy_stamp_is_upgraded_by_preparation() {
    let case = PreparationCase::new();
    let key = case.success(Action::Key);
    case.write(".target/dev-env/cloud-nix-prep.stamp", &key);
    case.success(Action::Main);
    case.assert_store_path(&path_source());
    assert_eq!(version(&case), Some(2.0));
    assert_eq!(case.count(&["nix", "build"]), 1);
}

#[test]
fn partial_version_one_manifest_requires_full_discovery() {
    let case = PreparationCase::new();
    case.add_store_path(&path_source());
    let key = case.success(Action::Key);
    let record = Json::Obj(vec![
        ("version".into(), Json::Num(1.0)),
        ("key".into(), Json::Str(key)),
        (
            "paths".into(),
            Json::Arr(
                sorted(vec![path_a(), path_b()])
                    .into_iter()
                    .map(Json::Str)
                    .collect(),
            ),
        ),
    ]);
    case.write(".target/dev-env/cloud-nix-prep.stamp", &record.write());
    case.success(Action::Main);
    assert_eq!(version(&case), Some(2.0));
    assert!(case.manifest_paths().contains(&path_source()));
    assert_eq!(case.count(&["nix", "derivation", "show"]), 1);
}

#[test]
fn configure_only_does_not_require_a_ca_or_call_nix() {
    let case = PreparationCase::new();
    std::fs::remove_file(case.path("proxy-ca")).unwrap();
    case.success(Action::Configure);
    assert!(case.path(".config/nix/nix.conf").is_file());
    assert!(!case.stamp.exists());
    assert!(case.events().is_empty());
}

#[test]
fn without_a_ca_preparation_remains_a_no_op() {
    let case = PreparationCase::new();
    std::fs::remove_file(case.path("proxy-ca")).unwrap();
    case.success(Action::Main);
    assert!(!case.stamp.exists());
    assert!(!case.path(".config/nix/nix.conf").exists());
    assert!(case.events().is_empty());
}

#[test]
fn mismatched_archive_source_is_skipped_for_a_cache_substitute() {
    let case = PreparationCase::new();
    let output = case.invoke("mismatch", Action::Main);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("skipped fixture-source"));
    assert_eq!(case.manifest_paths(), sorted(vec![path_a(), path_b()]));
}

#[test]
fn output_path_may_come_from_the_derivation_environment() {
    let case = PreparationCase::new();
    let output = case.invoke("env-out", Action::Main);
    assert_eq!(output.status.code(), Some(0), "{:?}", output.stderr);
    assert_eq!(case.manifest_paths(), all_paths());
}
