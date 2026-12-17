use crate::launch_case::copy_tree;
use crate::support::{CWD_COMMAND, EnvironmentCase, Run, host_tool};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

#[test]
fn sourced_path_preserves_unlock_cwd_arguments_and_status() {
    let e = EnvironmentCase::new();
    let host_bin = e.origin.join("host bin");
    fs::create_dir(&host_bin).unwrap();
    symlink(host_tool("flock"), host_bin.join("flock")).unwrap();
    let code = "pwd -P; for a; do printf '%s\\n' \"$a\"; done; exit 23";
    let args = ["/bin/sh", "-c", code, "sh", "two words", "", "*"];
    let path = format!("./host bin:{}", e.environment(&Run::new())["PATH"]);
    let run = Run::new()
        .env("DEV_TEST_SHELL_PATH", "/no-host-flock")
        .env("PATH", path);
    let result = e.invoke(&args, run);
    assert_eq!(
        result.status.code(),
        Some(23),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let expected = format!("{}\ntwo words\n\n*\n", e.origin.display());
    assert_eq!(String::from_utf8_lossy(&result.stdout), expected);
    e.success(&[], Run::new());
    assert_eq!(e.count("print-dev-env"), 1);
}

#[test]
fn file_boundaries_are_part_of_the_key() {
    let e = EnvironmentCase::new();
    let first = e.success(&[], Run::new());
    e.case.write("nix/a.nix", "12");
    e.case.write("nix/b.nix", "3");
    assert_ne!(e.success(&[], Run::new()), first);
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn renamed_inputs_change_the_key() {
    let e = EnvironmentCase::new();
    let first = e.success(&[], Run::new());
    fs::rename(e.case.path("nix/b.nix"), e.case.path("nix/renamed.nix")).unwrap();
    assert_ne!(e.success(&[], Run::new()), first);
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn input_names_can_contain_spaces() {
    let e = EnvironmentCase::new();
    e.case.write("nix/name with spaces.nix", "1");
    e.success(&[], Run::new());
    assert_eq!(e.count("print-dev-env"), 1);
}

#[test]
fn missing_required_input_stops_preparation() {
    let e = EnvironmentCase::new();
    fs::remove_file(e.case.path("tools/scripts/dev/mold-linker")).unwrap();
    let result = e.invoke(&[], Run::new());
    assert!(!result.status.success());
    assert_eq!(e.count("print-dev-env"), 0);
    assert!(e.published().is_empty());
}

#[test]
fn distinct_worktrees_do_not_reuse_a_shared_cache() {
    let e = EnvironmentCase::new();
    let other = e.case.path("other-checkout");
    fs::create_dir(&other).unwrap();
    for directory in ["tools", "nix"] {
        copy_tree(&e.case.path(directory), &other.join(directory));
    }
    for name in ["flake.nix", "flake.lock"] {
        fs::copy(e.case.path(name), other.join(name)).unwrap();
    }
    fs::create_dir(e.case.path(".target")).unwrap();
    symlink(e.case.path(".target"), other.join(".target")).unwrap();
    let first = e.success(&[], Run::new());
    let second = e.success(&[], Run::new().script(other.join("tools/scripts/dev/dev")));
    assert_ne!(
        Path::new(&first).file_name(),
        Path::new(&second).file_name()
    );
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn symlink_alias_reuses_the_canonical_worktree_cache() {
    let e = EnvironmentCase::new();
    let alias = e.case.path("alias");
    symlink(e.root(), &alias).unwrap();
    let script = alias.join("tools/scripts/dev/dev");
    let first = e.success(&[], Run::new());
    assert_eq!(e.success(&[], Run::new().script(script.clone())), first);
    assert_eq!(e.count("print-dev-env"), 1);
    let cwd = e.success(&CWD_COMMAND, Run::new().script(script));
    assert_eq!(cwd, e.origin.display().to_string());
}

#[test]
fn warm_reuse_requires_the_profile() {
    let e = EnvironmentCase::new();
    let first = e.success(&[], Run::new());
    assert_eq!(e.success(&[], Run::new()), first);
    assert_eq!(e.count("print-dev-env"), 1);
    for name in crate::launch_case::names_in(&e.directory, |n| n.starts_with("profile-")) {
        fs::remove_file(e.directory.join(name)).unwrap();
    }
    e.success(&[], Run::new());
    assert_eq!(e.count("print-dev-env"), 2);
}

#[test]
fn cleanup_only_removes_owned_cache_names() {
    let e = EnvironmentCase::new();
    let unrelated = e.case.write(".target/dev-env/unrelated.sh", "keep\n");
    let manual = e.case.write(".target/dev-env/profile-manual", "keep\n");
    let old = e.success(&[], Run::new());
    e.case.write("nix/a.nix", "42");
    e.success(&[], Run::new());
    assert!(!Path::new(&old).exists());
    assert!(unrelated.is_file());
    assert!(manual.is_file());
}

#[test]
fn cleanup_recognizes_only_nix_shell_directories() {
    let e = EnvironmentCase::new();
    let top = |dir: &Path| Run::new().env("DEV_TEST_BUILD_TOP", dir.display().to_string());
    let unrelated = e.case.path("unrelated-empty-directory");
    fs::create_dir(&unrelated).unwrap();
    e.success(&CWD_COMMAND, top(&unrelated));
    assert!(unrelated.is_dir());
    let generated = e.case.path("nix-shell.fixture");
    fs::create_dir(&generated).unwrap();
    e.success(&CWD_COMMAND, top(&generated).env("STILRA_DEV_REFRESH", "1"));
    assert!(!generated.exists());
    let nested = e.case.path("nix-shell.parent/unrelated-child");
    fs::create_dir_all(&nested).unwrap();
    e.success(&CWD_COMMAND, top(&nested).env("STILRA_DEV_REFRESH", "1"));
    assert!(nested.is_dir());
}
