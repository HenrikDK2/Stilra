//! `stilra-dev`: the one repository dev tool.
//!
//! Layout: one directory per owner under `src/`; each exposes `COMMANDS` from its `mod.rs` and
//! is listed once in `GROUPS`. Parts fill their own directory and never touch each other's.
//! Shared helpers live in `common`. Exit code 0 is success; a failing command prints to stderr.

mod checks;
mod memo;
mod ops;
mod tables;

use std::process::ExitCode;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;

const GROUPS: &[&[Command]] = &[checks::COMMANDS, ops::COMMANDS, tables::COMMANDS];

fn usage() -> ExitCode {
    eprintln!("usage: stilra-dev <command> [args]\n");

    for command in GROUPS.iter().flat_map(|group| group.iter()) {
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

    match GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .find(|command| command.name == name)
    {
        Some(command) => memo::run(command.name, rest, command.run),
        None => usage(),
    }
}
