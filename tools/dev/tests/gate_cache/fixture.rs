//! An isolated checkout and stand-ins for the gate and its runtime tools.

use crate::support::Repo;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

pub(super) const JOURNEY: &str = r#"#!/bin/sh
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
if test -n "${WM_PROFILE:-}"; then
    printf 'profile\n' > "$WM_PROFILE"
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

pub(super) struct Fixture {
    pub(super) repo: Repo,
    pub(super) base: String,
    pub(super) middle: String,
    path: String,
}

impl Fixture {
    pub(super) fn new() -> Self {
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

    pub(super) fn run(&self, changed: bool, split: &str, extra: &[&str]) -> String {
        self.run_with_profile(changed, split, extra, None)
    }

    pub(super) fn run_with_profile(
        &self,
        changed: bool,
        split: &str,
        extra: &[&str],
        profile: Option<&str>,
    ) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-dev"));
        command.arg("gate");
        for stage in ["lint", "shipped", "tests"] {
            command.args(["--skip", stage]);
        }
        if changed {
            command.arg("--changed");
        }

        command
            .args(extra)
            .env_clear()
            .env("PATH", &self.path)
            .env("CARGO_TARGET_DIR", ".target")
            .env("GATE_CPU_SPLIT", split)
            .current_dir(&self.repo.dir);
        if let Some(profile) = profile {
            command.env("WM_PROFILE", profile);
        }

        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    pub(super) fn calls(&self) -> usize {
        fs::read_to_string(self.repo.dir.join(".target/journey-calls"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    pub(super) fn markers(&self) -> usize {
        fs::read_dir(self.repo.dir.join(".target/gate-cache"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("journey-"))
            .count()
    }

    pub(super) fn install_git_hook(&self) {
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

    pub(super) fn move_main_after_scope_reads(&self, reads: usize) {
        self.repo.write(".target/ref-move-to", &self.middle);
        self.repo
            .write(".target/ref-diffs-left", &reads.to_string());
    }
}
