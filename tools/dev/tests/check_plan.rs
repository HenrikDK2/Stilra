//! Exercise the real check-plan binary in a locked, isolated workspace.
mod support;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::Command;
use support::Repo;

const LEAF: &str = "libs/support/leaf/src/lib.rs";

fn workspace() -> Repo {
    let repo = Repo::new("topic", "plan");
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers=['libs/support/*','libs/platform/*']\nresolver='2'\n",
    );
    for (name, deps) in [
        ("leaf", ""),
        ("builder", "[build-dependencies]\nleaf={path='../leaf'}"),
        (
            "consumer",
            "[dev-dependencies]\nbuilder={path='../builder'}",
        ),
        ("other", ""),
    ] {
        let root = format!("libs/support/{name}");
        repo.write(
            &format!("{root}/Cargo.toml"),
            &format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n{deps}\n"),
        );
        repo.write(&format!("{root}/src/lib.rs"), "//! Fixture crate.\n");
    }
    // Keep the repository's checked test-only upward edges in this small graph.
    for (name, kind, deps) in [
        ("stilra-keymap", "dev-dependencies", &["stilra-test"][..]),
        (
            "stilra-fakes",
            "dependencies",
            &["stilra-dbus", "stilra-wlclient"],
        ),
        (
            "stilra-journey",
            "dependencies",
            &["stilra-dbus", "stilra-image", "wm"],
        ),
        ("stilra-journey-boot", "dependencies", &["stilra-dbus"]),
    ] {
        let mut manifest = format!("[package]\nname='{name}'\nversion='0.1.0'\n[{kind}]\n");
        for dep in deps {
            repo.write(
                &format!("libs/support/{dep}/Cargo.toml"),
                &format!("[package]\nname='{dep}'\nversion='0.1.0'\n"),
            );
            repo.write(
                &format!("libs/support/{dep}/src/lib.rs"),
                "//! Fixture crate.\n",
            );
            manifest.push_str(&format!("{dep}={{path='../../support/{dep}'}}\n"));
        }
        repo.write(&format!("libs/platform/{name}/Cargo.toml"), &manifest);
        repo.write(
            &format!("libs/platform/{name}/src/lib.rs"),
            "//! Fixture crate.\n",
        );
    }
    repo.write("libs/support/input", "fixture");
    repo.write(
        LEAF,
        "//! Fixture leaf.\npub const DATA: &str = include_str!(\"../../input\");\n",
    );
    repo.write("scripts/checks/line-limit-exempt", "");
    assert!(
        Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(&repo.dir)
            .status()
            .unwrap()
            .success()
    );
    repo.commit("workspace");
    repo
}

fn tool(repo: &Repo, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(args)
        .current_dir(&repo.dir)
        .env("CARGO_NET_OFFLINE", "true")
        .env("STILRA_BASE_SHA", "HEAD")
        .output()
        .unwrap()
}

fn plan(repo: &Repo, expected: &[&str]) {
    let before = repo.git(&["status", "--porcelain"]);
    let run = tool(repo, &["check-plan"]);
    assert!(run.status.success(), "{run:?}");
    let out = String::from_utf8(run.stdout).unwrap();
    assert!(!out.contains("test-harness exception:"), "{out}");
    for fragment in expected {
        assert!(out.contains(fragment), "missing {fragment:?}\n{out}");
    }
    assert_eq!(before, repo.git(&["status", "--porcelain"]));
    assert!(!repo.dir.join(".target").exists());
    let docs = tool(repo, &["check-docs-sync"]);
    let local = out.split("Agent policy CI docs").next().unwrap();
    assert_eq!(
        docs.status.success(),
        !local.contains("docs blocked:") && !local.contains("docs missing:"),
        "{out}"
    );
}

#[test]
fn remote_tags_staged_renames_and_head_reversions() {
    let repo = workspace();
    plan(
        &repo,
        &["no usable main", "docs blocked:", "tests: workspace"],
    );
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    plan(&repo, &["branch: empty delta", "journey: required"]);
    repo.write(LEAF, "//! Fixture leaf.\npub fn changed() {}\n");
    repo.commit("leaf");
    repo.git(&["tag", "main"]);
    repo.git(&["tag", "origin/main"]);
    let sha = repo.git(&["rev-parse", "HEAD~1"]);
    plan(
        &repo,
        &[
            "refs/remotes/origin/main",
            &sha,
            "(branch;",
            "tests: builder, consumer, leaf",
            "builder <- build",
            "consumer <- dev",
            "docs missing:",
            "Agent policy CI docs",
            "docs: no companion required",
        ],
    );
    assert_eq!(
        tool(&repo, &["scope", "affected"]).stdout,
        b"builder\nconsumer\nleaf\n"
    );
    repo.git(&["restore", "--source=HEAD~1", "--staged", "--worktree", LEAF]);
    plan(
        &repo,
        &[
            "branch: empty delta",
            "working tree;",
            "lint Clippy: builder, consumer, leaf",
            "tests: workspace",
        ],
    );
    repo.git(&["restore", "--source=HEAD", "--staged", "--worktree", LEAF]);
    repo.git(&["branch", "main", "HEAD"]);
    plan(
        &repo,
        &[
            "base: refs/heads/main",
            "lint Clippy: none",
            "tests: workspace",
        ],
    );
    repo.write("libs/support/leaf/src/util.rs", "pub fn util() {}");
    repo.git(&["add", "."]);
    plan(
        &repo,
        &[
            "util.rs",
            "branch + working tree",
            "tests: builder, consumer, leaf",
        ],
    );
    repo.commit("add module");
    repo.git(&["branch", "-f", "main", "HEAD"]);
    repo.git(&[
        "mv",
        "libs/support/leaf/src/util.rs",
        "libs/support/leaf/src/new.rs",
    ]);
    plan(
        &repo,
        &["util.rs", "new.rs", "tests: builder, consumer, leaf"],
    );
}

#[test]
fn script_and_non_source_fallbacks_preserve_distinct_stage_policies() {
    let repo = workspace();
    repo.git(&["branch", "main"]);
    repo.write("libs/support/input", "new");
    plan(
        &repo,
        &[
            "leaf <- reads",
            "tests: builder, consumer, leaf",
            "journey: outside",
        ],
    );
    repo.git(&["restore", "libs/support/input"]);
    repo.write("docs/development/checks.md", "update");
    plan(
        &repo,
        &["tests: none", "lint Clippy: none", "journey: outside"],
    );
    repo.write("assets/unclaimed", "unknown");
    plan(&repo, &["tests: workspace (no owner", "journey: outside"]);
    repo.write(
        "scripts/dev/nested/command",
        &format!("#!/bin/sh\n{}", "true\n".repeat(301)),
    );
    plan(&repo, &["1 over 300", "journey: required"]);
    let result = tool(&repo, &["check-lines"]);
    assert!(!result.status.success());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("301 code lines")
    );
    repo.write("scripts/dev/nested/command", &"plain\n".repeat(301));
    assert!(tool(&repo, &["check-lines"]).status.success());
    assert_eq!(
        tool(&repo, &["check-plan", "--write"]).status.code(),
        Some(2)
    );
}

#[test]
fn native_names_and_ci_changes_do_not_disappear() {
    let repo = workspace();
    repo.git(&["branch", "main"]);
    repo.write(".github/workflows/test.yml", "test");
    plan(
        &repo,
        &[
            "tests: workspace (shared build",
            "journey: required",
            "docs missing:",
        ],
    );
    repo.write("docs/development/development-log.md", "work");
    plan(&repo, &["docs covered:"]);
    repo.write("libs/support/leaf/src/line\nbreak.rs", "");
    plan(&repo, &[r"line\nbreak.rs"]);
    std::fs::write(
        repo.dir
            .join(OsStr::from_bytes(b"libs/support/leaf/src/opaque\xff.rs")),
        "",
    )
    .unwrap();
    plan(
        &repo,
        &[
            "non-UTF-8",
            "docs blocked:",
            r"opaque\xFF.rs",
            "journey: required",
        ],
    );
    repo.write("Cargo.toml", "bad manifest");
    plan(&repo, &["selection blocked:", "Do not narrow checks."]);
}
