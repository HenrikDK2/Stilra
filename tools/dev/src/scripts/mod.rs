//! Ports of the former shell tools under `tools/scripts/dev`.

mod agent_guest;
mod cloud_env;
mod cloud_packages;
mod cloud_setup;
mod dev_cache;
mod dev_env;
mod dev_guard;
mod dev_key;
mod dev_prepare;
mod dev_reap;
mod dev_run;
mod doctor;
mod env_util;
mod fmt_check;
mod guest_image;
mod nix_out;
mod prepush;
mod prepush_hook;
mod q;
mod shallow_share;
mod shared_cache;
mod tty_check;
mod wait;
mod wait_for;

use crate::Command;

/// Commands that run in the caller's directory instead of the repository root.
pub const KEEP_CWD: &[&str] = &["dev", "q", "wait-for", "shallow-share", "dev-guard"];

pub const COMMANDS: &[Command] = &[
    Command {
        name: "cloud-env",
        help: "[--exports]: shell exports for native cloud builds (eval the output)",
        run: cloud_env::run,
    },
    Command {
        name: "shared-cache",
        help: "--exports: sccache, ruff cache and parallelism exports for the dev wrapper",
        run: shared_cache::run,
    },
    Command {
        name: "shallow-share",
        help: "[DIR]: share a shallow clone's boundary with a linked worktree",
        run: shallow_share::run,
    },
    Command {
        name: "cloud-packages",
        help: "native|guest [--check]: private Debian 13 amd64 tools; prints the install path",
        run: cloud_packages::run,
    },
    Command {
        name: "doctor",
        help: "[docs|journey|nix]: offline readiness check",
        run: doctor::run,
    },
    Command {
        name: "cloud-setup",
        help: "warm a cloud container: fetch, build, test binaries, Nix outputs",
        run: cloud_setup::run,
    },
    Command {
        name: "agent-guest",
        help: "shm|zip: focused tests in an offline QEMU guest",
        run: agent_guest::run,
    },
    Command {
        name: "dev",
        help: "[--root ROOT] [CMD...]: run CMD in the cached Nix dev shell (no CMD: print the env file)",
        run: dev_env::run,
    },
    Command {
        name: "q",
        help: "[-s] CMD...: run CMD, log all output, print a bounded view",
        run: q::run,
    },
    Command {
        name: "wait-for",
        help: "PATH [PATTERN] [TIMEOUT_SECONDS=600]: block until the file exists and matches",
        run: wait_for::run,
    },
    Command {
        name: "wait",
        help: "[--max-minutes N] [--until-file PATH]: foreground wait for a CI run, origin move or file (max 10 min)",
        run: wait::run,
    },
    Command {
        name: "nix-out",
        help: "NAME: store path of a flake package without evaluating the flake when unchanged",
        run: nix_out::run,
    },
    Command {
        name: "fmt-check",
        help: "rustfmt --check with a content-hash cache",
        run: fmt_check::run,
    },
    Command {
        name: "prepush",
        help: "fast pre-push checks for changed paths",
        run: prepush::run,
    },
    Command {
        name: "install-prepush-hook",
        help: "[--uninstall]: install a git pre-push hook running `just prepush`",
        run: prepush_hook::run,
    },
    Command {
        name: "dev-guard",
        help: "packages ARG... | zero-tests FILE: loud early errors for cargo runs through the dev wrapper",
        run: dev_guard::run,
    },
    Command {
        name: "tty-check",
        help: "live KMS check from a text VT: refusals, `--dry-run`, then a traced run [wm args]",
        run: tty_check::run,
    },
];
