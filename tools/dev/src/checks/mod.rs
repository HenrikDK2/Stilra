//! Repository checks (`just lint` runs them): one module per check, each listed in `COMMANDS`.

mod crates;
mod crates_scan;
mod lines;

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
];
