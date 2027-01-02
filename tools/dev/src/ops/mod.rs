//! Repository code lookup, verification and review commands.

mod affected;
mod agent_doc_paths;
mod agent_paths;
pub(crate) mod agent_routes;
mod cache_files;
mod check_cache;
mod check_gate;
mod gate;
mod gate_cache;
mod gate_evidence;
mod gate_full;
mod gate_run;
mod gate_summary;
mod layout_tests;
mod review;
mod scope;
mod test_cache;
mod test_cache_run;
mod test_crates;
pub(crate) mod test_packages;
mod util;
mod verdict;
mod verdict_base;

use crate::Command;
pub(crate) use affected::UNIT_FILTER;
pub(crate) use test_crates::list_tests;

fn run_layout_tests(args: &[String]) -> std::process::ExitCode {
    crate::common::finish(match args {
        [word] => layout_tests::run(word),
        _ => Err("usage: layout-tests WORD".into()),
    })
}

pub const COMMANDS: &[Command] = &[
    Command {
        name: "layout-tests",
        help: "WORD: test packages and journeys matching a layout word",
        run: run_layout_tests,
    },
    Command {
        name: "affected",
        help: "targeted crate tests and journeys: [--units] [PATH...] (default: branch + edits)",
        run: affected::run,
    },
    Command {
        name: "gate",
        help: "lint, shipped builds, tests and journeys in parallel, one line each",
        run: gate::run,
    },
    Command {
        name: "check",
        help: "check gate: format, lints, tests, release build",
        run: check_gate::run,
    },
    Command {
        name: "test-crates",
        help: "nextest and doctests for named or changed crates",
        run: test_crates::run,
    },
    Command {
        name: "verdict",
        help: "build + affected tests for the diff, five lines",
        run: verdict::run_verdict,
    },
    Command {
        name: "review",
        help: "branch status, stat and a scoped or small patch",
        run: review::run,
    },
];
