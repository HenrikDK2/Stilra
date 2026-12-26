use super::*;
use crate::common::testing::TempDir;

fn binary(path: &Path, kind: &str, tests: &[&str]) -> Binary {
    Binary {
        id: "pkg::bin/pkg".into(),
        package: "pkg".into(),
        path: path.to_path_buf(),
        kind: kind.into(),
        tests: tests.iter().map(|t| t.to_string()).collect(),
    }
}

fn declaration(inputs: &[&Path]) -> Declared {
    Declared {
        unit: true,
        integration: false,
        inputs: inputs.iter().map(|p| p.display().to_string()).collect(),
    }
}

/// A package directory with a test binary and one fixture, and the key for it.
fn setup() -> (TempDir, Binary, Declared) {
    let dir = TempDir::new("test-cache");
    let exe = dir.write("target/pkg-test", "binary one");
    dir.write("pkg/Cargo.toml", "[package]");
    dir.write("pkg/fixtures/data.txt", "fixture one");
    dir.write("outside/font.ttf", "font one");
    let declared = declaration(&[&dir.join("outside/font.ttf")]);

    (dir, binary(&exe, "bin", &["a"]), declared)
}

fn key_of(dir: &TempDir, binary: &Binary, declared: &Declared, context: &str) -> String {
    key(binary, declared, &dir.join("pkg"), &[], context).expect("key")
}

#[test]
fn identical_inputs_give_the_same_key() {
    let (dir, binary, declared) = setup();

    assert_eq!(
        key_of(&dir, &binary, &declared, "c"),
        key_of(&dir, &binary, &declared, "c")
    );
}

#[test]
fn a_changed_binary_changes_the_key() {
    let (dir, binary, declared) = setup();
    let before = key_of(&dir, &binary, &declared, "c");
    dir.write("target/pkg-test", "binary two");

    assert_ne!(before, key_of(&dir, &binary, &declared, "c"));
}

#[test]
fn a_changed_fixture_in_the_package_changes_the_key() {
    let (dir, binary, declared) = setup();
    let before = key_of(&dir, &binary, &declared, "c");
    dir.write("pkg/fixtures/data.txt", "fixture two");

    assert_ne!(before, key_of(&dir, &binary, &declared, "c"));
}

#[test]
fn a_changed_or_missing_declared_input_changes_the_key() {
    let (dir, binary, declared) = setup();
    let before = key_of(&dir, &binary, &declared, "c");
    dir.write("outside/font.ttf", "font two");
    let changed = key_of(&dir, &binary, &declared, "c");
    std::fs::remove_file(dir.join("outside/font.ttf")).unwrap();

    assert_ne!(before, changed);
    assert_ne!(changed, key_of(&dir, &binary, &declared, "c"));
}

#[test]
fn rust_sources_do_not_change_the_key_but_the_filter_does() {
    let (dir, binary, declared) = setup();
    let before = key_of(&dir, &binary, &declared, "c");
    dir.write("pkg/src/lib.rs", "fn main() {}");

    assert_eq!(before, key_of(&dir, &binary, &declared, "c"));
    assert_ne!(before, key_of(&dir, &binary, &declared, "other filter"));
}

#[test]
fn only_declared_nonflaky_binaries_are_eligible() {
    let (_dir, unit, declared) = setup();
    let integration = binary(Path::new("x"), "test", &["a"]);

    assert!(eligible(&unit, Some(&declared)));
    assert!(!eligible(&unit, None), "undeclared packages never cache");

    for kind in ["example", "bench", "unknown"] {
        assert!(!eligible(
            &binary(Path::new("x"), kind, &["a"]),
            Some(&declared)
        ));
    }

    assert!(
        !eligible(&integration, Some(&declared)),
        "integration needs its own opt-in"
    );
    assert!(!eligible(
        &binary(Path::new("x"), "bin", &["a", "Retry_Flaky_case"]),
        Some(&declared)
    ));
    assert!(!eligible(
        &binary(Path::new("x"), "bin", &[]),
        Some(&declared)
    ));
}

#[test]
fn entries_store_passes_and_a_miss_is_none() {
    let key = format!("unit-test-{}", std::process::id());
    assert_eq!(lookup(&key), None);
    store(&key, 1234);
    assert_eq!(lookup(&key), Some(1234));
    for incomplete in [
        format!("pass {key} 123"),
        "pass another-key 123\n".into(),
        "pass 123".into(),
    ] {
        std::fs::write(entry(&key), incomplete).unwrap();
        assert_eq!(lookup(&key), None);
    }

    let _ = std::fs::remove_file(entry(&key));
}

#[test]
fn manifest_declarations_parse() {
    let text = "[package]\nname = \"x\"\n\n[package.metadata.stilra-test-cache]\nunit = true\ninputs = [\"libs/a.ttf\"]\n\n[dependencies]\nx.workspace = true\n";

    assert_eq!(
        declared(text),
        Some(Declared {
            unit: true,
            integration: false,
            inputs: vec!["libs/a.ttf".into()]
        })
    );
    assert_eq!(declared("[package]\nname = \"x\"\n"), None);
}

#[test]
fn exclusion_names_each_binary() {
    assert_eq!(
        exclusion(&["a::b", "c"]),
        "not (binary_id(=a::b) | binary_id(=c))"
    );
}

#[test]
fn malformed_inventory_cannot_exclude_a_partially_listed_suite() {
    let suite = r#"{"status":"listed","package-name":"pkg","binary-path":"/tmp/test","kind":"lib","testcases":{"test_a":{"filter-match":{"status":"matches"}}}}"#;
    for text in [
        format!(r#"{{"test-count":2,"rust-suites":{{"a":{suite}}}}}"#),
        format!(r#"{{"test-count":1,"rust-suites":{{"a":{suite},"b":{{"status":"listed"}}}}}}"#),
    ] {
        assert_eq!(
            binaries(&Json::parse(&text).unwrap()).into_iter().count(),
            0,
            "{text}"
        );
    }
}

#[test]
fn same_size_and_restored_mtime_cannot_reuse_a_pass() {
    let (dir, binary, declared) = setup();
    let before = key_of(&dir, &binary, &declared, "c");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&binary.path)
        .unwrap();
    let mtime = file.metadata().unwrap().modified().unwrap();
    std::fs::write(&binary.path, "binary two").unwrap();
    file.set_modified(mtime).unwrap();
    assert_ne!(before, key_of(&dir, &binary, &declared, "c"));
}

#[test]
fn broken_input_inside_package_prevents_a_cache_key() {
    let (dir, binary, declared) = setup();
    std::os::unix::fs::symlink("missing", dir.join("pkg/broken")).unwrap();
    assert!(key(&binary, &declared, &dir.join("pkg"), &[], "c").is_none());
}
