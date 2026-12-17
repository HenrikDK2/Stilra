//! Named symlink inputs must either change the key or fail before generation.

use crate::launch_case::which;
use crate::support::{EnvironmentCase, Run};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

fn assert_invalid_input(e: &EnvironmentCase) {
    let result = e.invoke(&[], Run::new());
    assert!(!result.status.success());
    assert!(!result.stderr.is_empty());
    assert_eq!(e.count("print-dev-env"), 0);
    assert!(e.published().is_empty());
}

#[test]
fn linked_file_contents_change_the_key() {
    let e = EnvironmentCase::new();
    let target = e.case.write("external/input.nix", "1");
    symlink("../external/input.nix", e.case.path("nix/linked.nix")).unwrap();
    let before = e.success(&[], Run::new());
    fs::write(target, "2").unwrap();
    assert_ne!(e.success(&[], Run::new()), before);
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn linked_directory_contents_change_the_key() {
    let e = EnvironmentCase::new();
    let target = e.case.write("external/module/input.nix", "1");
    symlink("../external/module", e.case.path("nix/linked")).unwrap();
    let before = e.success(&[], Run::new());
    fs::write(target, "2").unwrap();
    assert_ne!(e.success(&[], Run::new()), before);
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn retargeting_identical_contents_changes_the_key() {
    let e = EnvironmentCase::new();
    e.case.write("nix/a.nix", "same");
    e.case.write("nix/b.nix", "same");
    let link = e.case.path("nix/linked.nix");
    symlink("a.nix", &link).unwrap();
    let before = e.success(&[], Run::new());
    fs::remove_file(&link).unwrap();
    symlink("b.nix", &link).unwrap();
    assert_ne!(e.success(&[], Run::new()), before);
}

#[test]
fn intermediate_link_spelling_changes_the_key() {
    let e = EnvironmentCase::new();
    e.case.write("external/input.nix", "same");
    let intermediate = e.case.path("external/alias.nix");
    symlink("input.nix", &intermediate).unwrap();
    symlink("../external/alias.nix", e.case.path("nix/linked.nix")).unwrap();
    let before = e.success(&[], Run::new());
    fs::remove_file(&intermediate).unwrap();
    symlink("./input.nix", &intermediate).unwrap();
    assert_ne!(e.success(&[], Run::new()), before);
}

#[test]
fn dangling_link_stops_preparation() {
    let e = EnvironmentCase::new();
    symlink("absent.nix", e.case.path("nix/missing.nix")).unwrap();
    assert_invalid_input(&e);
}

#[test]
fn directory_cycle_stops_preparation() {
    let e = EnvironmentCase::new();
    symlink(".", e.case.path("nix/cycle")).unwrap();
    assert_invalid_input(&e);
}

#[test]
fn link_cycle_stops_preparation() {
    let e = EnvironmentCase::new();
    symlink("right", e.case.path("nix/left")).unwrap();
    symlink("left", e.case.path("nix/right")).unwrap();
    assert_invalid_input(&e);
}

#[test]
fn special_file_stops_preparation() {
    let e = EnvironmentCase::new();
    let status = std::process::Command::new(which("mkfifo"))
        .arg(e.case.path("nix/unsupported"))
        .status()
        .unwrap();
    assert!(status.success());
    assert_invalid_input(&e);
}

#[test]
fn missing_tree_stops_preparation() {
    let e = EnvironmentCase::new();
    fs::rename(e.case.path("nix"), e.case.path("removed-nix")).unwrap();
    assert_invalid_input(&e);
}

#[test]
fn hash_read_failure_stops_preparation() {
    let e = EnvironmentCase::new();
    let actual = which("sha256sum");
    let command = e.case.write(
        "bin/sha256sum",
        &format!(
            "#!/usr/bin/env bash\nfor argument do if [[ $argument = nix/a.nix ]]; then\n\
             echo 'fixture input read failed' >&2; exit 7; fi; done\nexec '{}' \"$@\"\n",
            actual.display()
        ),
    );
    fs::set_permissions(command, fs::Permissions::from_mode(0o755)).unwrap();
    assert_invalid_input(&e);
}
