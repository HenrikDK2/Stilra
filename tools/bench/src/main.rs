//! Repository benchmark tool: the desktop stress run (`just stress`), the side-by-side crate
//! microbenchmarks (`just bench`).

mod client;
mod clock;
mod collector;
mod compile;
mod deadline;
mod env;
mod fixture_io;
mod frame;
mod ledger;
mod micro;
mod private_bus;
mod proc;
mod session;
mod signal;
pub use stilra_tool_common::slot;
mod stats;
mod stress;
mod stress_batch;
mod stress_compare;
mod stress_load;
mod stress_probe;
mod stress_ref;
mod stress_spans;

use std::process::ExitCode;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "bench",
        help: concat!(
            "one crate's benches/ at two versions side by side: CRATE [FILTER] ",
            "[--base REF] [--head REF|worktree] [--rounds N] [--json]"
        ),
        run: micro::run,
    },
    Command {
        name: "ledger",
        help: "optimize-from-profile ledger of captures: CAPTURE_DIR_OR_ZIP... OUT.md",
        run: ledger::run,
    },
    Command {
        name: "ledger-status",
        help: "merge package status files (id | status | reason) into the ledger: OUT.md STATUS.md...",
        run: ledger::run_status,
    },
    Command {
        name: "compile",
        help: concat!(
            "compile cost of a change, base against head in warm lanes (perf instructions): ",
            "[--base REF] [--head REF] [--profile flow|bench-fast|release] [--touch CRATE]... ",
            "[--package PKG]... [--runs N] [--prefixes]"
        ),
        run: compile::run,
    },
    Command {
        name: "bench-startup",
        help: concat!(
            "app start to first mapped frame, cold and warm, icon counters: BIN_DIR ",
            "[--base BIN_DIR] [--apps a,b] [--runs N] [--cold-runs N] [--json]"
        ),
        run: stress::startup::run,
    },
    Command {
        name: "bench-stress-ref",
        help: "stress a branch or commit in its Nix environment: REF [--runs N] [-- STRESS_ARGS...]",
        run: stress_ref::run,
    },
    Command {
        name: "stress-batch",
        help: "screen opt switches on a lane: REF --switches a,b,c [--design pb|foldover|ofat] [--replicates N] [-- STRESS_ARGS]",
        run: stress_batch::run,
    },
    Command {
        name: "stress-compare",
        help: "saved stress captures, base against head: BASE_RUNDIR... -- HEAD_RUNDIR... [--all] (2+ runs per side)",
        run: stress_compare::run,
    },
    Command {
        name: "bench-stress",
        help: concat!(
            "~100-window desktop at scale 1.15 with mouse focus, reorder, send and toggles; ",
            "lag, CPU and the profile report: BIN_DIR [--windows N] [--firefox N] [--files N] ",
            "[--terminals N] [--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] ",
            "[--panel-services] [--out DIR]"
        ),
        run: stress::run,
    },
];

fn usage() -> ExitCode {
    eprintln!("usage: stilra-bench <command> [args]\n");

    for command in COMMANDS {
        eprintln!("  {:<18} {}", command.name, command.help);
    }

    ExitCode::from(2)
}

fn main() -> ExitCode {
    // Every command works with repo-relative paths.
    let _ = std::env::set_current_dir(common::repo::root());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, rest)) = args.split_first() else {
        return usage();
    };

    match COMMANDS.iter().find(|command| command.name == name) {
        Some(command) => (command.run)(rest),
        None => usage(),
    }
}
