//! Gate passes belong to the resolved branch scope, environment and current runtime inputs.
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::Repo;

const JOURNEY: &str = r#"#!/bin/sh
set -eu
test "$#" = 1
test "$1" = journey
printf 'ran\n' >> .target/journey-calls
if test -f .target/main-next; then
    git update-ref refs/heads/main "$(cat .target/main-next)"
    rm .target/main-next
fi
if test -f .target/change-just; then
    printf '\n# changed tool\n' >> .target/bin/just
    rm .target/change-just
fi
"#;

// Let real Git finish one scope read, then move main before returning that read to the gate.
const GIT: &str = r#"#!/bin/sh
set -eu
real=$(cat .target/git-real)
if test "$1" = diff && test -f .target/ref-diffs-left; then
    left=$(cat .target/ref-diffs-left)
    if test "$left" = 1; then
        "$real" "$@" > .target/scope-before-move
        "$real" update-ref refs/heads/main "$(cat .target/ref-move-to)"
        rm .target/ref-diffs-left
        cat .target/scope-before-move
        exit 0
    fi
    printf '%s\n' "$((left - 1))" > .target/ref-diffs-left
fi
exec "$real" "$@"
"#;

struct Fixture {
    repo: Repo,
    base: String,
    middle: String,
    path: String,
}

impl Fixture {
    fn new() -> Self {
        let repo = Repo::new("main", "gate");
        repo.write("packages/stilra-wm/a.rs", "initial\n");
        repo.write("packages/stilra-wm/b.rs", "initial\n");
        repo.commit("initial session inputs");
        let base = repo.git(&["rev-parse", "HEAD"]);
        repo.git(&["switch", "-q", "-c", "topic"]);
        repo.write("packages/stilra-wm/b.rs", "intermediate\n");
        repo.commit("intermediate session input");
        let middle = repo.git(&["rev-parse", "HEAD"]);
        repo.write("packages/stilra-wm/a.rs", "changed\n");
        repo.write("packages/stilra-wm/b.rs", "initial\n");
        repo.commit("candidate restores one input");
        // The isolated environment has no rustup home or default toolchain.
        repo.write(
            ".target/bin/rustc",
            "#!/bin/sh\ntest \"$1\" = -V && echo 'rustc fixture'\n",
        );
        fs::set_permissions(
            repo.dir.join(".target/bin/rustc"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        repo.write(".target/bin/just", JOURNEY);
        fs::set_permissions(
            repo.dir.join(".target/bin/just"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let path = format!(
            "{}:{}",
            repo.dir.join(".target/bin").display(),
            std::env::var("PATH").unwrap()
        );

        Self {
            repo,
            base,
            middle,
            path,
        }
    }

    fn run(&self, changed: bool, split: &str, extra: &[&str]) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-dev"));
        command.arg("gate");
        for stage in ["lint", "shipped", "tests"] {
            command.args(["--skip", stage]);
        }
        if changed {
            command.arg("--changed");
        }
        let output = command
            .args(extra)
            .env_clear()
            .env("PATH", &self.path)
            .env("CARGO_TARGET_DIR", ".target")
            .env("GATE_CPU_SPLIT", split)
            .current_dir(&self.repo.dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn calls(&self) -> usize {
        fs::read_to_string(self.repo.dir.join(".target/journey-calls"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    fn markers(&self) -> usize {
        fs::read_dir(self.repo.dir.join(".target/gate-cache"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("journey-"))
            .count()
    }

    fn install_git_hook(&self) {
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|path| path.join("git"))
            .find(|path| path.is_file())
            .unwrap();
        self.repo.write(".target/git-real", real.to_str().unwrap());
        self.repo.write(".target/bin/git", GIT);
        fs::set_permissions(
            self.repo.dir.join(".target/bin/git"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }

    fn move_main_after_scope_reads(&self, reads: usize) {
        self.repo.write(".target/ref-move-to", &self.middle);
        self.repo
            .write(".target/ref-diffs-left", &reads.to_string());
    }
}

#[test]
fn advancing_main_changes_scope_without_changing_the_candidate_tree() {
    for changed in [false, true] {
        let fixture = Fixture::new();
        let tree = fixture.repo.git(&["rev-parse", "HEAD^{tree}"]);
        assert!(!fixture.run(changed, "0", &[]).contains("cached"));
        assert!(fixture.run(changed, "0", &[]).contains("cached"));
        assert_eq!(fixture.calls(), 1);

        fixture
            .repo
            .git(&["update-ref", "refs/heads/main", &fixture.middle]);
        assert_eq!(fixture.repo.git(&["rev-parse", "HEAD^{tree}"]), tree);
        assert!(fixture.repo.git(&["status", "--porcelain"]).is_empty());
        assert!(!fixture.run(changed, "0", &[]).contains("cached"));
        assert!(fixture.run(changed, "0", &[]).contains("cached"));
        assert_eq!(fixture.calls(), 2);
    }
}

#[test]
fn local_main_and_origin_only_routing_cannot_share_a_pass() {
    let fixture = Fixture::new();
    // Tags cannot mask either branch when computing the cache key.
    fixture.repo.git(&["tag", "main"]);
    fixture.repo.git(&["tag", "origin/main"]);
    fixture
        .repo
        .git(&["update-ref", "refs/remotes/origin/main", &fixture.base]);
    fixture.repo.git(&["update-ref", "-d", "refs/heads/main"]);
    fixture.run(false, "0", &[]);
    assert!(fixture.run(false, "0", &[]).contains("cached"));

    fixture
        .repo
        .git(&["update-ref", "refs/heads/main", &fixture.base]);
    assert!(!fixture.run(false, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn a_scope_change_during_execution_cannot_publish_the_old_pass() {
    let fixture = Fixture::new();
    fixture.repo.write(".target/main-next", &fixture.middle);
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 0);

    fixture
        .repo
        .git(&["update-ref", "refs/heads/main", &fixture.base]);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn cpu_split_changes_invalidate_an_otherwise_identical_pass() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    assert!(!fixture.run(true, "1", &[]).contains("cached"));
    assert!(fixture.run(true, "1", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}

#[test]
fn changed_runtime_tools_are_rechecked_before_recording_a_pass() {
    let fixture = Fixture::new();
    fixture.repo.write(".target/change-just", "");
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 0);

    fixture.repo.write(".target/bin/just", JOURNEY);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn unavailable_toolchain_identity_disables_pass_reuse() {
    let fixture = Fixture::new();
    fixture
        .repo
        .write(".target/bin/rustc", "#!/bin/sh\nexit 23\n");
    fs::set_permissions(
        fixture.repo.dir.join(".target/bin/rustc"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    fixture.run(true, "0", &[]);
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.calls(), 2);
    assert_eq!(fixture.markers(), 0);
}

#[test]
fn explicit_uncached_runs_and_dirty_trees_still_execute_the_stage() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.markers(), 1);
    assert!(!fixture.run(true, "0", &["--no-cache"]).contains("cached"));
    fixture
        .repo
        .write("packages/stilra-wm/a.rs", "uncommitted\n");
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 3);
    assert_eq!(fixture.markers(), 1);
}

#[test]
fn scope_is_snapshotted_before_planning_session_coverage() {
    let fixture = Fixture::new();
    fixture.repo.write("packages/stilra-wm/a.rs", "initial\n");
    fixture.repo.write("README.md", "candidate notes\n");
    fixture
        .repo
        .commit("documentation-only candidate against old main");
    fixture.install_git_hook();
    fixture.move_main_after_scope_reads(1);
    fixture.run(true, "0", &[]);
    assert_eq!(
        fixture.calls(),
        1,
        "new main makes session coverage necessary"
    );
    assert_eq!(
        fixture.markers(),
        0,
        "scope changed since the initial snapshot"
    );
}

#[test]
fn main_movement_after_planning_invalidates_an_existing_cache_hit() {
    let fixture = Fixture::new();
    fixture.install_git_hook();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    fixture.move_main_after_scope_reads(2);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
    assert_eq!(
        fixture.markers(),
        1,
        "the changed scope cannot publish a pass"
    );
    fixture.run(true, "0", &[]);
    assert_eq!(fixture.calls(), 3);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
}

#[test]
fn unchanged_tree_with_a_new_embedded_revision_must_run_again() {
    let fixture = Fixture::new();
    fixture.run(true, "0", &[]);
    assert!(fixture.run(true, "0", &[]).contains("cached"));
    let tree = fixture.repo.git(&["rev-parse", "HEAD^{tree}"]);
    fixture.repo.commit("new revision with identical files");
    assert_eq!(fixture.repo.git(&["rev-parse", "HEAD^{tree}"]), tree);
    assert!(!fixture.run(true, "0", &[]).contains("cached"));
    assert_eq!(fixture.calls(), 2);
}
