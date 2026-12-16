//! Repository code lookup, verification and review commands.

mod affected;
pub(crate) mod agent_context;
mod agent_documents;
mod agent_manifest;
mod agent_manifest_path;
mod agent_options;
mod agent_packet;
mod agent_paths;
pub(crate) mod agent_routes;
mod args;
mod cache_files;
mod check_cache;
mod check_gate;
mod check_plan;
mod ctx;
mod ctx_cache;
mod ctx_cmds;
mod ctx_history;
mod ctx_impact;
mod ctx_index;
mod ctx_parse;
mod ctx_pyfacts;
mod ctx_rank;
pub(crate) mod ctx_rust;
mod ctx_shards;
mod ctx_terms;
#[cfg(test)]
mod ctx_tests;
mod ctx_walk;
mod docs;
mod explore;
mod gate;
mod gate_cache;
mod gate_full;
mod gate_run;
mod gate_summary;
mod layout_tests;
mod prune_caches;
mod prune_targets;
mod read;
mod review;
mod scope;
mod test_crates;
mod test_packages;
mod util;
mod verdict;
mod verdict_base;

use crate::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "check-plan",
        help: "explain gate --changed, package checks and documentation without running them",
        run: check_plan::run,
    },
    Command {
        name: "agent-context",
        help: "role guidance: lead|worker [--area NAME] [PATH...] [--list | --explain] [--session ID --manifest OUT --since IN] [--max-bytes N]",
        run: agent_context::run,
    },
    Command {
        name: "check-agent-context",
        help: "validate every agent document route and native entrypoint",
        run: agent_context::run_check,
    },
    Command {
        name: "affected",
        help: "targeted crate tests and journeys for a change: [PATH...] (default: branch + edits)",
        run: affected::run,
    },
    Command {
        name: "prune-targets",
        help: "delete build output of worktrees idle for N hours and stale shared caches: [--hours N] [--dry-run]",
        run: prune_targets::run,
    },
    Command {
        name: "read",
        help: "numbered lines with a read limit",
        run: read::run,
    },
    Command {
        name: "explore",
        help: "rg hits with context, 8 KiB",
        run: explore::run,
    },
    Command {
        name: "section",
        help: "one Markdown section by heading",
        run: docs::run_section,
    },
    Command {
        name: "layout",
        help: "architecture layout entries by word",
        run: docs::run_layout,
    },
    Command {
        name: "gate",
        help: "lint, tests and journeys in parallel, five lines",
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
    Command {
        name: "ctx",
        help: "code retrieval: find, show, outline, impact",
        run: ctx::run,
    },
];
