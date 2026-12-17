//! Launchers that replaced the Python scripts: private session, test sandbox, cache seeding.

use crate::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "cloud-nix-prep",
        help: "trust the cloud proxy CA in Nix and fill GitHub sources from git: [--configure-only | installable]",
        run: crate::nix_prep::run,
    },
    Command {
        name: "sandbox",
        help: concat!(
            "run a test in an empty mount, process, network and IPC namespace: ",
            "[--bench] [--appimage-runtime P] CMD..."
        ),
        run: crate::sandbox::run,
    },
    Command {
        name: "session",
        help: concat!(
            "operate one private headless wm: ",
            "[run CMD... | start [wm options] | launch CMD... | stop | dump]"
        ),
        run: crate::session::run,
    },
    Command {
        name: "seed-target",
        help: "seed an empty worktree .target from other local Cargo build caches",
        run: crate::seed::run,
    },
];
