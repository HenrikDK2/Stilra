//! Ports of the former shell tools under `tools/scripts/dev`.

mod fmt_check;
mod nix_out;
mod prepush;
mod prepush_hook;
mod q;
mod tty_check;
mod wait;
mod wait_for;

use crate::Command;

/// Commands that run in the caller's directory instead of the repository root.
pub const KEEP_CWD: &[&str] = &["q", "wait-for"];

pub const COMMANDS: &[Command] = &[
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
        name: "tty-check",
        help: "live KMS check from a text VT: refusals, `--dry-run`, then a traced run [wm args]",
        run: tty_check::run,
    },
];
