//! The read-only review preview against an isolated Git history.

use super::review_size::{measure, preview};
use crate::common::testing::TempDir;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Review",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");

    output.stdout
}

#[test]
fn refuse_binary_counts() {
    let error = measure(b"-\t-\tdemo.rs\0").unwrap_err();

    assert!(
        error.contains("binary Rust input") && error.contains("demo.rs"),
        "{error}"
    );
}

#[test]
fn path_bytes() {
    let data = measure(b"3\t2\tpackages/a/src/\n\xff.rs\x001\t0\tpackages/a/tests/a.rs\0").unwrap();

    assert_eq!(data.components.len(), 1);
    assert_eq!(data.production.added, 3);
    assert_eq!(data.tests.paths, 1);
}

#[test]
fn trailers_and_staged_scope() {
    let folder = TempDir::new("review-size");
    let dir = folder.path();
    git(dir, &["init", "--quiet"]);
    git(dir, &["commit", "--allow-empty", "-m", "baseline"]);
    folder.write("code.rs", "one\ntwo\n");
    git(dir, &["add", "code.rs"]);
    git(
        dir,
        &["commit", "-m", "change", "-m", "Development-Log: First"],
    );
    folder.write("code.rs", "staged\n");
    folder.write("tests.rs", "test\n");
    git(dir, &["add", "code.rs", "tests.rs"]);
    folder.write("code.rs", "extra\nline\n");
    let before = git(dir, &["diff", "--cached"]);

    let message = b"subject\n\nDevelopment-Log: Second\nOther: ignore\n";
    let report = preview(dir, "HEAD^", Some(message)).unwrap();

    assert_eq!(report.log, ["First", "Second"]);
    assert_eq!(
        (
            report.measure.all.paths,
            report.measure.all.added,
            report.measure.all.deleted
        ),
        (2, 2, 0)
    );
    assert_eq!(
        preview(dir, "HEAD", None)
            .unwrap()
            .measure
            .production
            .deleted,
        2
    );
    assert_eq!(git(dir, &["diff", "--cached"]), before);
}
