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
mod ctx;
mod ctx_cache;
mod ctx_cmds;
mod ctx_disk;
mod ctx_history;
mod ctx_impact;
mod ctx_index;
mod ctx_parse;
mod ctx_rank;
pub(crate) mod ctx_rust;
mod ctx_scan;
mod ctx_shards;
mod ctx_snap;
mod ctx_terms;
#[cfg(test)]
mod ctx_tests;
mod ctx_walk;
mod docs;
mod gate;
mod gate_cache;
mod gate_full;
mod gate_run;
mod gate_summary;
mod hook_bash;
mod hook_bash_rules;
#[cfg(test)]
mod hook_bash_tests;
mod hook_fix;
#[cfg(test)]
mod hook_fix_tests;
mod hook_io;
mod hook_pre;
mod hook_raw;
mod hook_session;
#[cfg(test)]
mod hook_session_tests;
mod hook_token;
mod hook_token_state;
#[cfg(test)]
mod hook_token_tests;
mod hook_turn;
mod layout_tests;
mod read;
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

pub const COMMANDS: &[Command] = &[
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
        name: "read",
        help: "numbered lines with a read limit",
        run: read::run,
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
    Command {
        name: "hook-bash",
        help: "Claude Code Bash PreToolUse hook (stdin JSON): heavy commands, sleep polling, raw reads",
        run: hook_bash::run,
    },
    Command {
        name: "hook-token",
        help: "Claude Code token-saving hook (stdin JSON): big reads, rereads, broad greps and agents",
        run: hook_token::run,
    },
    Command {
        name: "hook-pre",
        help: "Claude Code PreToolUse hook (stdin JSON): hook-bash then hook-token in one process",
        run: hook_pre::run,
    },
    Command {
        name: "hook-turn",
        help: "Claude Code PostToolBatch hook (stdin JSON): reminder to batch tool calls",
        run: hook_turn::run,
    },
    Command {
        name: "hook-session",
        help: "Claude Code session-status hooks (stdin JSON): pre | post",
        run: hook_session::run,
    },
];
