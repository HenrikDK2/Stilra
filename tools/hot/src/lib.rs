//! `stilra-hot`: the hot-path repository tools (agent hooks, code retrieval, read, section, layout, q).
//!
//! A separate small crate so that its sources rarely change and a session rarely compiles it.
//! `stilra-dev` keeps everything else and only borrows the Rust lexer.

mod ctx;
mod ctx_cache;
mod ctx_cmds;
mod ctx_disk;
mod ctx_history;
mod ctx_impact;
mod ctx_index;
mod ctx_parse;
mod ctx_rank;
mod ctx_scan;
mod ctx_shards;
mod ctx_snap;
mod ctx_terms;
#[cfg(test)]
mod ctx_tests;
mod ctx_walk;
mod docs;
mod hook_bash;
mod hook_bash_rules;
#[cfg(test)]
mod hook_bash_tests;
mod hook_cat;
#[cfg(test)]
mod hook_cat_tests;
mod hook_fix;
#[cfg(test)]
mod hook_fix_tests;
mod hook_io;
mod hook_pre;
mod hook_raw;
mod hook_recat;
mod hook_session;
#[cfg(test)]
mod hook_session_tests;
mod hook_token;
mod hook_token_state;
#[cfg(test)]
mod hook_token_tests;
mod hook_turn;
mod q;
mod read;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;
use stilra_tool_common::rustlex as ctx_rust;

/// Commands that run in the caller's directory instead of the repository root.
pub const KEEP_CWD: &[&str] = &["q"];

pub const COMMANDS: &[Command] = &[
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
        name: "ctx",
        help: "code retrieval: find, show, outline, impact",
        run: ctx::run,
    },
    Command {
        name: "q",
        help: "[-s] CMD...: run CMD, print a bounded view of its output",
        run: q::run,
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
