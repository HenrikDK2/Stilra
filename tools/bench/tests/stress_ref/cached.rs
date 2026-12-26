//! A cached build checkout is kept, clean and invisible to the caller's repository.

use super::evidence::manifest;
use super::fixture::{Fixture, assert_success, git_at};
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

#[test]
fn cached_worktree_is_kept_clean_and_not_registered_in_the_caller_repository() {
    let fixture = Fixture::new();
    let cache = fixture.root.join("cache");
    let before = fixture.snapshot();
    let output = fixture
        .command(&["topic/stress", "--runs", "1"])
        .env("STILRA_STRESS_CACHE", "1")
        .env("STILRA_STRESS_CACHE_DIR", &*cache)
        .output()
        .unwrap();
    assert_success(&output);
    let found = manifest(&fixture.artifact());
    assert_eq!(found.get("worktree_cached"), &super::Json::Bool(true));
    let tree = Path::new(found.get("worktree").as_str().unwrap());
    assert!(
        tree.starts_with(cache.join("stilra-stress-build")),
        "{tree:?}"
    );
    assert!(tree.join(".git").exists());
    assert_eq!(
        git_at(tree, &["rev-parse", "HEAD"]),
        fixture.remote_revision
    );
    assert_eq!(
        git_at(tree, &["status", "--porcelain", "--untracked-files=normal"]),
        ""
    );
    assert_eq!(fixture.snapshot(), before);
    assert_eq!(
        fixture
            .git(&["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    let reused = fixture
        .command(&["topic/stress", "--runs", "1"])
        .env("STILRA_STRESS_CACHE", "1")
        .env("STILRA_STRESS_CACHE_DIR", &*cache)
        .output()
        .unwrap();
    assert_success(&reused);
    assert!(String::from_utf8_lossy(&reused.stdout).contains("reusing cached build"));
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn a_busy_cache_lane_uses_a_private_checkout_and_keeps_both_captures() {
    let fixture = Fixture::new();
    let cache = fixture.root.join("cache");
    let hold = fixture.root.join("hold");
    fs::write(&hold, "").unwrap();
    let command = || {
        let mut command = fixture.command(&["HEAD", "--runs", "1", "--lane", "shared"]);
        command
            .env("STILRA_STRESS_CACHE", "1")
            .env("STILRA_STRESS_CACHE_DIR", &*cache);
        command
    };
    let first = command()
        .env("STRESS_REF_HOLD_FILE", &*hold)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = fixture.root.join("calls/001/cwd");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !started.is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }

    let second = started.is_file().then(|| command().output());
    fs::remove_file(hold).unwrap();
    assert_success(&first.wait_with_output().unwrap());
    assert_success(&second.expect("first workload did not start").unwrap());
    assert_eq!(fixture.call_count(), 2);
    let cached = fixture.call_text(1, "cwd");
    let private = fixture.call_text(2, "cwd");
    assert!(Path::new(cached.trim()).starts_with(&*cache));
    assert_ne!(cached, private);
    assert!(!Path::new(private.trim()).exists());

    let mut reports = fs::read_dir(fixture.repo.join(".target/stress"))
        .unwrap()
        .map(|entry| {
            entry
                .unwrap()
                .path()
                .join("run-001/captures/profile/report.md")
        })
        .filter(|file| file.is_file())
        .map(|file| fs::read_to_string(file).unwrap())
        .collect::<Vec<_>>();
    reports.sort();
    assert_eq!(reports, ["capture for run 1\n", "capture for run 2\n"]);
}
