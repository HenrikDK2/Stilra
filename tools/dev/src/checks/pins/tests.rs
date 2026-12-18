use super::*;
use crate::common::testing::TempDir;

const MANIFEST_TEXT: &str = r#"
[[pin]]
name = "PipeWire ABI"
nixpkgs = "pipewire"
pinned = "1.6.11"
min = "1.6.11"
verified = "1.6.12"
files = ["abi.rs"]
text = ['PIPEWIRE_VERSION: &str = "{pinned}"', 'MIN: &str = "{min}"']

[[pin]]
name = "keymap"
nixpkgs = "libxkbcommon"
pinned = "1.13.2"
match = "minor"
files = ["layouts.rs"]
text = ["libxkbcommon {pinned}"]
"#;

fn tree() -> TempDir {
    let directory = TempDir::new("pins");
    directory.write(
        "abi.rs",
        "pub const PIPEWIRE_VERSION: &str = \"1.6.11\";\npub const MIN: &str = \"1.6.11\";\n",
    );
    directory.write("layouts.rs", "//! generated with libxkbcommon 1.13.2\n");
    directory
}

fn check(directory: &TempDir, releases: &[(&str, &str)]) -> Vec<String> {
    let pins = parse(MANIFEST_TEXT).unwrap();

    problems(directory.path(), &pins, |attribute| {
        releases
            .iter()
            .find(|(name, _)| *name == attribute)
            .map(|(_, release)| (*release).to_owned())
            .ok_or_else(|| format!("no {attribute}"))
    })
}

#[test]
fn matching_locked_releases_pass() {
    let directory = tree();

    let found = check(
        &directory,
        &[("pipewire", "1.6.11"), ("libxkbcommon", "1.13.5")],
    );

    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_nixpkgs_bump_names_the_pin_both_releases_and_the_procedure() {
    let directory = tree();

    let found = check(
        &directory,
        &[("pipewire", "1.6.12"), ("libxkbcommon", "1.14.0")],
    );

    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found[0].starts_with("PipeWire ABI: flake.lock's nixpkgs has pipewire 1.6.12"));
    assert!(found[0].contains("pinned to 1.6.11"));
    assert!(found[0].contains(PROCEDURE));
    assert!(found[1].contains("libxkbcommon 1.14.0"));
}

#[test]
fn code_that_disagrees_with_the_manifest_fails() {
    let directory = tree();
    directory.write("abi.rs", "pub const PIPEWIRE_VERSION: &str = \"1.6.12\";\n");

    let found = check(
        &directory,
        &[("pipewire", "1.6.11"), ("libxkbcommon", "1.13.2")],
    );

    assert_eq!(found.len(), 2, "{found:#?}");
    assert!(found.iter().all(|line| line.contains("abi.rs lacks")));
}

#[test]
fn versions_out_of_order_and_unknown_precision_fail() {
    let directory = tree();
    let text = MANIFEST_TEXT.replace("verified = \"1.6.12\"", "verified = \"1.6.9\"");
    let pins = parse(&text).unwrap();

    let found = problems(directory.path(), &pins[..1], |_| Ok("1.6.11".into()));

    assert!(found[0].contains("min <= pinned <= verified"), "{found:#?}");
    assert!(parse(&MANIFEST_TEXT.replace("\"minor\"", "\"major\"")).is_err());
}

#[test]
fn the_repository_manifest_parses_and_its_files_agree() {
    let pins = parse(&std::fs::read_to_string(repo::root().join(MANIFEST)).unwrap()).unwrap();

    let found = problems(repo::root(), &pins, |_| Err("offline".into()));

    assert_eq!(found.len(), pins.len(), "{found:#?}");
    assert!(found.iter().all(|line| line.ends_with("offline")));
}
