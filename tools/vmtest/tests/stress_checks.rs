//! Ports of the former stress_command_test.py and stress_worktree_test.py cases.

use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::json::Json;
use stilra_tool_common::testing::TempDir;
use stilra_vmtest::stress::command::{CACHED_SCRIPT, DEVENV, inner_command};
use stilra_vmtest::stress::worktree::verify_worktree;

const WORKLOAD: [&str; 2] = ["--windows", "1"];
const ENTRY: &str = "ab12ab12ab12ab12ab12ab12ab12ab12";

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn tail(run: &str) -> Vec<String> {
    words(&["just", "bench-stress", "--windows", "1", "--out", run])
}

fn cached(file: &str, script: &str, tail: &[String]) -> Vec<String> {
    let mut command = words(&[
        "bash",
        "-c",
        script,
        "bench-stress-ref",
        file,
        "env",
        "CARGO_TARGET_DIR=.target",
        "STILRA_BENCH_PROFILE=release",
    ]);
    command.extend_from_slice(tail);

    command
}

#[test]
fn old_form_is_accepted() {
    let mut command = words(&[
        "nix",
        "develop",
        ".",
        "--command",
        "bash",
        "env",
        "CARGO_TARGET_DIR=.target",
    ]);
    command.extend(tail(".target/stress/run-002"));

    assert!(inner_command(&command, &WORKLOAD, 2).is_ok());
}

#[test]
fn cached_form_is_accepted() {
    let file = format!("{DEVENV}/{ENTRY}.sh");
    let command = cached(&file, CACHED_SCRIPT, &tail(".target/stress/run-002"));
    let inner = inner_command(&command, &WORKLOAD, 2).unwrap();

    assert_eq!(inner[inner.len() - 6..], tail(".target/stress/run-002")[..]);
}

#[test]
fn rejects_malformed_commands() {
    let good = tail(".target/stress/run-002");
    let bad = [
        cached(
            &format!("{DEVENV}/{ENTRY}.sh"),
            r#"source "$1"; shift; exec "$@""#,
            &good,
        ),
        cached(&format!("{DEVENV}/../{ENTRY}.sh"), CACHED_SCRIPT, &good),
        cached(&format!("{DEVENV}/sub/{ENTRY}.sh"), CACHED_SCRIPT, &good),
        cached(&format!("{DEVENV}/ABCD.sh"), CACHED_SCRIPT, &good),
        cached(&format!("/tmp/{ENTRY}.sh"), CACHED_SCRIPT, &good),
        cached(
            &format!("{DEVENV}/{ENTRY}.sh"),
            CACHED_SCRIPT,
            &tail(".target/stress/run-009"),
        ),
        words(&["bash", "-c", "exec", "x"]),
    ];

    for command in &bad {
        assert!(inner_command(command, &WORKLOAD, 2).is_err(), "{command:?}");
    }
}

fn git(tree: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args([
            "-C",
            &tree.to_string_lossy(),
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );

    String::from_utf8_lossy(&done.stdout).trim().to_string()
}

struct Cache {
    _root: TempDir,
    base: PathBuf,
    tree: PathBuf,
    revision: String,
}

fn cache() -> Cache {
    let root = TempDir::new("stress-worktree");
    let base = root.path().join("cache");
    let tree = base.join(ENTRY).join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    git(&tree, &["init", "-q"]);
    std::fs::write(tree.join(".gitignore"), ".target\n").unwrap();
    git(&tree, &["add", ".gitignore"]);
    git(&tree, &["commit", "-qm", "x"]);
    let revision = git(&tree, &["rev-parse", "HEAD"]);

    Cache {
        _root: root,
        base,
        tree,
        revision,
    }
}

fn manifest(worktree: &Path, cached: bool) -> Json {
    Json::Obj(vec![
        (
            "worktree".to_string(),
            Json::Str(worktree.to_string_lossy().into_owned()),
        ),
        ("worktree_cached".to_string(), Json::Bool(cached)),
    ])
}

#[test]
fn clean_cached_checkout_is_accepted() {
    let cache = cache();
    std::fs::create_dir(cache.tree.join(".target")).unwrap();

    assert!(verify_worktree(&manifest(&cache.tree, true), &cache.revision, &cache.base).is_ok());
}

#[test]
fn cached_rejections() {
    let cache = cache();
    let check = |tree: &Path, cached: bool, revision: &str| {
        verify_worktree(&manifest(tree, cached), revision, &cache.base)
    };

    assert!(check(&cache.tree, true, &"0".repeat(40)).is_err());
    assert!(check(&cache.tree, false, &cache.revision).is_err());
    let outside = cache.base.parent().unwrap().join("other/tree");
    assert!(check(&outside, true, &cache.revision).is_err());
    std::fs::write(cache.tree.join("stray"), "x").unwrap();
    assert!(check(&cache.tree, true, &cache.revision).is_err());
}

#[test]
fn cached_checkout_must_exist() {
    let cache = cache();
    let gone = cache
        .base
        .join("cd34cd34cd34cd34cd34cd34cd34cd34")
        .join("tree");

    assert!(verify_worktree(&manifest(&gone, true), &cache.revision, &cache.base).is_err());
}

#[test]
fn uncached_worktree_must_be_removed() {
    let cache = cache();
    let outside = cache.base.parent().unwrap().join("stress-worktrees/label");

    assert!(verify_worktree(&manifest(&outside, false), &cache.revision, &cache.base).is_ok());
    std::fs::create_dir_all(&outside).unwrap();
    assert!(verify_worktree(&manifest(&outside, false), &cache.revision, &cache.base).is_err());
}
