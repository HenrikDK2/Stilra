//! Failed preparation never publishes or damages a completion record.

use crate::launch_case::{mtime_ns, names_in};
use crate::support::{Action, PreparationCase, path_b};

fn assert_failure_without_completion(mode: &str) {
    let case = PreparationCase::new();
    assert_failure_in(&case, mode);
}

fn assert_failure_in(case: &PreparationCase, mode: &str) {
    let output = case.invoke(mode, Action::Main);
    assert_ne!(output.status.code(), Some(0));
    assert!(!case.stamp.exists());
}

#[test]
fn failed_dry_run_does_not_publish_success() {
    assert_failure_without_completion("dry-run-fails");
}

#[test]
fn failed_path_evaluation_does_not_publish_success() {
    assert_failure_without_completion("eval-fails");
}

#[test]
fn empty_expected_path_does_not_publish_success() {
    assert_failure_without_completion("eval-empty");
}

#[test]
fn fixed_output_mismatch_does_not_publish_success() {
    // A mismatched archive source may be covered by a cache substitute, but a mismatched
    // flake input never is: start with the second input missing from the store.
    let case = PreparationCase::new();
    case.remove_store_path(&path_b());
    assert_failure_in(&case, "mismatch");
}

#[test]
fn missing_derivation_output_path_does_not_publish_success() {
    assert_failure_without_completion("missing-output");
}

#[test]
fn failed_derivation_query_does_not_publish_success() {
    assert_failure_without_completion("query-fails");
}

#[test]
fn invalid_derivation_query_does_not_publish_success() {
    assert_failure_without_completion("query-invalid");
}

#[test]
fn empty_derivation_query_does_not_publish_success() {
    assert_failure_without_completion("query-empty");
}

fn assert_previous_completion_is_preserved(mode: &str) {
    let case = PreparationCase::new();
    case.success(Action::Main);
    let previous = (std::fs::read(&case.stamp).unwrap(), mtime_ns(&case.stamp));
    case.write("nix/a.nix", "42");
    assert_ne!(case.invoke(mode, Action::Main).status.code(), Some(0));
    assert_eq!(
        (std::fs::read(&case.stamp).unwrap(), mtime_ns(&case.stamp)),
        previous
    );
    let leftovers = names_in(case.stamp.parent().unwrap(), |name| {
        name.starts_with(".cloud-nix-prep.") && name.ends_with(".new")
    });
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn failed_refresh_preserves_previous_completion() {
    assert_previous_completion_is_preserved("dry-run-fails");
}

#[test]
fn failed_atomic_publication_preserves_previous_completion() {
    assert_previous_completion_is_preserved("replace-fails");
}

#[test]
fn invalid_user_configuration_survives_preparation() {
    let case = PreparationCase::new();
    let path = case.path(".config/nix/nix.conf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents = b"setting = \xff\n";
    std::fs::write(&path, contents).unwrap();
    assert!(!case.invoke("normal", Action::Configure).status.success());
    assert_eq!(std::fs::read(path).unwrap(), contents);
}

#[test]
fn existing_configuration_bytes_and_mode_survive_appending() {
    use std::os::unix::fs::PermissionsExt;
    let case = PreparationCase::new();
    let path = case.path(".config/nix/nix.conf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents = b"setting = value\n\n\n\n";
    std::fs::write(&path, contents).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    case.success(Action::Configure);
    let combined = std::fs::read(&path).unwrap();
    assert!(combined.starts_with(contents));
    case.success(Action::Configure);
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(combined, std::fs::read(path).unwrap());
}

#[test]
fn interrupted_configuration_is_completed_once() {
    let case = PreparationCase::new();
    let path = case.path(".config/nix/nix.conf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "custom = value\n# stilra cloud-nix-prep v2\nssl-cert",
    )
    .unwrap();
    case.success(Action::Configure);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("custom = value\n"));
    assert_eq!(text.matches("# stilra cloud-nix-prep v2").count(), 1);
    assert!(text.contains("extra-trusted-public-keys = "));
    case.success(Action::Configure);
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
}
