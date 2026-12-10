//! Repository checks (`just lint` runs them): one module per check, each listed in `COMMANDS`.

mod attribution;
mod budget;
mod crates;
mod crates_scan;
mod deps;
mod lines;
mod pystyle;
mod sources;
mod vclock;

use crate::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "check-crates",
        help: "crate graph, layers, unsafe opt-outs, cross-component includes [--references FILE]",
        run: crates::run,
    },
    Command {
        name: "check-lines",
        help: "300 code-line limit for tracked sources",
        run: lines::run,
    },
    Command {
        name: "check-budget",
        help: "size caps of the mandatory agent instructions",
        run: budget::run,
    },
    Command {
        name: "check-attribution",
        help: "no co-author or tool attribution in commits and files",
        run: attribution::run,
    },
    Command {
        name: "check-vclock",
        help: "real-time reads outside the allowlist",
        run: vclock::run,
    },
    Command {
        name: "check-deps",
        help: "direct dependency policy and the dependency register",
        run: deps::run,
    },
    Command {
        name: "check-python",
        help: "ruff check and format check of Python sources",
        run: pystyle::run,
    },
];
