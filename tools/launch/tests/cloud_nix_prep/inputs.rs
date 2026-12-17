//! The input key follows file contents, names and link structure; invalid inputs stop preparation.

use crate::support::{Action, PreparationCase};
use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

fn assert_key_changes(case: &PreparationCase, before: &str) {
    assert_ne!(case.success(Action::Key), before);
}

fn assert_invalid_input(case: &PreparationCase, mode: &str) {
    let output = case.invoke(mode, Action::Key);
    assert_ne!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert!(!case.stamp.exists());
    assert!(case.events().is_empty());
}

#[test]
fn linked_file_contents_change_the_key() {
    let case = PreparationCase::new();
    let target = case.write("external/input.nix", "1");
    symlink("../external/input.nix", case.path("nix/linked.nix")).unwrap();
    let before = case.success(Action::Key);
    fs::write(target, "2").unwrap();
    assert_key_changes(&case, &before);
}

#[test]
fn linked_directory_contents_change_the_key() {
    let case = PreparationCase::new();
    let target = case.write("external/module/input.nix", "1");
    symlink("../external/module", case.path("nix/linked")).unwrap();
    let before = case.success(Action::Key);
    fs::write(target, "2").unwrap();
    assert_key_changes(&case, &before);
}

#[test]
fn retargeting_identical_contents_changes_the_key() {
    let case = PreparationCase::new();
    case.write("nix/a.nix", "same");
    case.write("nix/b.nix", "same");
    let link = case.path("nix/linked.nix");
    symlink("a.nix", &link).unwrap();
    let before = case.success(Action::Key);
    fs::remove_file(&link).unwrap();
    symlink("b.nix", &link).unwrap();
    assert_key_changes(&case, &before);
}

#[test]
fn intermediate_link_spelling_changes_the_key() {
    let case = PreparationCase::new();
    case.write("external/input.nix", "same");
    let intermediate = case.path("external/alias.nix");
    symlink("input.nix", &intermediate).unwrap();
    symlink("../external/alias.nix", case.path("nix/linked.nix")).unwrap();
    let before = case.success(Action::Key);
    fs::remove_file(&intermediate).unwrap();
    symlink("./input.nix", &intermediate).unwrap();
    assert_key_changes(&case, &before);
}

#[test]
fn dangling_link_stops_preparation() {
    let case = PreparationCase::new();
    symlink("absent.nix", case.path("nix/missing.nix")).unwrap();
    assert_invalid_input(&case, "normal");
}

#[test]
fn directory_cycle_stops_preparation() {
    let case = PreparationCase::new();
    symlink(".", case.path("nix/cycle")).unwrap();
    assert_invalid_input(&case, "normal");
}

#[test]
fn link_cycle_stops_preparation() {
    let case = PreparationCase::new();
    symlink("right", case.path("nix/left")).unwrap();
    symlink("left", case.path("nix/right")).unwrap();
    assert_invalid_input(&case, "normal");
}

#[test]
fn special_file_stops_preparation() {
    let case = PreparationCase::new();
    let made = Command::new("mkfifo")
        .arg(case.path("nix/unsupported"))
        .status();
    assert!(made.unwrap().success());
    assert_invalid_input(&case, "normal");
}

#[test]
fn read_failure_does_not_return_a_key() {
    assert_invalid_input(&PreparationCase::new(), "key-read-fails");
}

#[test]
fn traversal_failure_does_not_return_a_key() {
    assert_invalid_input(&PreparationCase::new(), "key-walk-fails");
}

#[test]
fn bad_link_preserves_previous_completion() {
    let case = PreparationCase::new();
    case.success(Action::Main);
    let before = fs::read(&case.stamp).unwrap();
    symlink("absent.nix", case.path("nix/missing.nix")).unwrap();
    assert_ne!(case.invoke("normal", Action::Main).status.code(), Some(0));
    assert_eq!(fs::read(&case.stamp).unwrap(), before);
}

#[test]
fn file_boundaries_change_the_key() {
    let case = PreparationCase::new();
    let before = case.success(Action::Key);
    case.write("nix/a.nix", "12");
    case.write("nix/b.nix", "3");
    assert_key_changes(&case, &before);
}

#[test]
fn input_names_change_the_key() {
    let case = PreparationCase::new();
    let before = case.success(Action::Key);
    fs::rename(
        case.path("nix/b.nix"),
        case.path("nix/name with spaces.nix"),
    )
    .unwrap();
    assert_key_changes(&case, &before);
}

#[test]
fn two_callers_share_one_preparation() {
    let case = PreparationCase::new();
    let first = case.start("delay", Action::Main);
    case.await_build();
    let second = case.start("normal", Action::Main);

    for child in [first, second] {
        let output = case.finish(child);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    assert_eq!(case.count(&["nix", "build"]), 1);
}

#[test]
fn inputs_changed_during_preparation_are_not_stamped() {
    let case = PreparationCase::new();
    let child = case.start("delay", Action::Main);
    case.await_build();
    case.write("nix/a.nix", "42");
    let output = case.finish(child);
    assert_ne!(output.status.code(), Some(0));
    assert!(!case.stamp.exists());
    case.success(Action::Main);
    assert_eq!(case.count(&["nix", "build"]), 2);
}
