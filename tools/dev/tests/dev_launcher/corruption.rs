//! Build-script, mutation and registry-corruption phases of the host launcher regression.

use super::support::{Fixture, copy_tree, flag, owners, stamp_file};
use std::fs;
use std::path::PathBuf;

#[test]
fn build_scripts_and_edits_during_a_build_are_not_trusted() {
    let fx = Fixture::new();
    let root = fx.root.clone();
    let target = root.join(".target");
    let build_script = root.join("tools/dev/build.rs");
    fs::write(
        &build_script,
        "fn main() { println!(\"cargo:rustc-env=LAUNCHER_COMPILE_VALUE=script\"); }\n",
    )
    .unwrap();
    assert_eq!(fx.dev().field("compile_env"), "script");
    assert!(!flag(&fx.stamp(&target), "eligible"));
    assert_eq!(fx.dev().count("build"), 1);
    fs::remove_file(&build_script).unwrap();
    assert_eq!(fx.dev().field("compile_env"), "unset");
    let owner_file = owners(&target);
    let owner_before = fs::read(&owner_file).unwrap();
    let stamp = stamp_file(&target, "dev");
    let stamp_before = fs::read(&stamp).unwrap();
    let mutate = root.join("tools/dev/src/piece.rs").display().to_string();
    let result = fx
        .call("dev")
        .env("LAUNCHER_TEST_MUTATE", &mutate)
        .status(1)
        .run();
    assert!(result.out.stderr.contains("changed during validation") && result.count("build") == 3);
    assert!(result.out.stdout.is_empty() && fs::read(&owner_file).unwrap() == owner_before);
    assert_eq!(fs::read(&stamp).unwrap(), stamp_before);
    fx.dev();
}

/// Check cached dependency bytes before Cargo can compile them, using a private copy.
#[test]
fn corrupted_dependencies_are_refused_before_compiling() {
    let fx = Fixture::built();
    let target = fx.root.join(".target");
    let registry = fx.stamp(&target).get("registry").items()[0]
        .as_str()
        .unwrap()
        .to_owned();
    let source = PathBuf::from(registry);
    let name = source.parent().unwrap().file_name().unwrap().to_owned();
    let home = fx.base.join("registry home");
    let copied = home
        .join("registry/src")
        .join(&name)
        .join(source.file_name().unwrap());
    copy_tree(&source, &copied);
    let cache = source.ancestors().nth(3).unwrap();
    let archive = cache.join("cache").join(&name).join(format!(
        "{}.crate",
        source.file_name().unwrap().to_string_lossy()
    ));
    let copied_archive = home
        .join("registry/cache")
        .join(&name)
        .join(archive.file_name().unwrap());
    fs::create_dir_all(copied_archive.parent().unwrap()).unwrap();
    fs::copy(&archive, &copied_archive).unwrap();
    std::os::unix::fs::symlink(cache.join("index"), home.join("registry/index")).unwrap();
    let (owner_file, stamp) = (owners(&target), stamp_file(&target, "dev"));
    let (owner_before, stamp_before) = (fs::read(&owner_file).unwrap(), fs::read(&stamp).unwrap());
    for corrupted in [
        copied.join("src/lib.rs"),
        copied_archive,
        copied.join("build.rs"),
    ] {
        let contents = fs::read(&corrupted).ok();
        let mut changed = contents.clone().unwrap_or_default();
        changed.extend(b"\ncorrupted fixture\n");
        fs::write(&corrupted, changed).unwrap();
        let result = fx
            .call("dev")
            .env("CARGO_HOME", home.display().to_string())
            .status(1)
            .run();
        assert!(result.out.stderr.contains("locked regex-lite") && result.count("build") == 0);
        assert!(result.out.stdout.is_empty() && fs::read(&owner_file).unwrap() == owner_before);
        assert_eq!(fs::read(&stamp).unwrap(), stamp_before);
        match contents {
            Some(bytes) => fs::write(&corrupted, bytes).unwrap(),
            None => fs::remove_file(&corrupted).unwrap(),
        }
    }
}
