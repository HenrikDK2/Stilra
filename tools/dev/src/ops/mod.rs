//! Part B: reading, gate, lead, context and token tools. Add modules here and list them below.

mod args;
mod cache_files;
mod check_cache;
mod check_gate;
mod clock;
mod ctx;
mod ctx_cache;
mod ctx_cmds;
mod ctx_history;
mod ctx_impact;
mod ctx_index;
mod ctx_pack;
mod ctx_parse;
mod ctx_pyfacts;
mod ctx_rank;
mod ctx_rust;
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
mod journal;
mod lead_event;
mod lead_git;
mod ledger;
mod ledger_audit;
mod ledger_codex;
#[cfg(test)]
mod ledger_fixtures;
mod ledger_guard;
mod ledger_load;
mod ledger_replay;
mod ledger_row;
mod ledger_sha1;
mod ledger_source;
mod ledger_summary;
#[cfg(test)]
mod ledger_tests;
mod ledger_tsv;
mod ledger_walk;
mod merge;
mod merge_cli;
mod merge_stack;
mod orch;
mod orch_digest;
mod orch_observe;
#[cfg(test)]
mod orch_tests;
mod orchestrate;
mod preflight;
mod pyjson;
mod queue;
mod read;
mod report;
mod review;
mod scope;
mod sha256;
mod start;
mod state_view;
mod store;
mod test_crates;
mod test_packages;
mod transcript_report;
mod transcript_stats;
mod transcript_table;
mod util;
mod verdict;
mod verdict_base;
mod watch;

use crate::Command;

pub const COMMANDS: &[Command] = &[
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
        name: "last-report",
        help: "final report from saved list_events JSON",
        run: report::run,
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
        name: "merge",
        help: "squash-merge worker branches, gate, push, record (--queue, --status)",
        run: merge_cli::run,
    },
    Command {
        name: "state",
        help: "lead task and fact store: get, set, fact, query, check, view",
        run: state_view::run,
    },
    Command {
        name: "orchestrate",
        help: "poll worker branches, advance tasks, digest for the lead: run, tick, wait",
        run: orchestrate::run,
    },
    Command {
        name: "lead-event",
        help: "journal line, or --commit into the handoff; --sync Workers from state",
        run: lead_event::run,
    },
    Command {
        name: "ctx",
        help: "code retrieval: find, show, outline, impact, pack",
        run: ctx::run,
    },
    Command {
        name: "token-ledger",
        help: "content-free per-call ledger of agent sessions: ledger, summary, audit, replay",
        run: ledger::run,
    },
    Command {
        name: "transcript-stats",
        help: "token-flow statistics of Claude Code transcripts (jsonl): report or table",
        run: transcript_report::run,
    },
    Command {
        name: "watch",
        help: "one line per live worker branch",
        run: watch::run,
    },
    Command {
        name: "start",
        help: "session orientation: branch, main, dirty files, CPUs",
        run: start::run,
    },
];
