//! `stilra-dev`: the one repository dev tool.
//!
//! Layout: one directory per owner under `src/`; each exposes `COMMANDS` from its `mod.rs` and
//! is listed once in `GROUPS`. Parts fill their own directory and never touch each other's.
//! Shared helpers live in `common`. Exit code 0 is success; a failing command prints to stderr.

mod checks;
mod harden;
mod memo;
mod ops;
mod scripts;
mod session;
mod speed;
mod tables;

use std::process::ExitCode;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;

const GROUPS: &[&[Command]] = &[
    checks::COMMANDS,
    harden::COMMANDS,
    ops::COMMANDS,
    scripts::COMMANDS,
    session::COMMANDS,
    speed::COMMANDS,
    tables::COMMANDS,
];

fn usage() -> ExitCode {
    eprintln!("usage: stilra-dev <command> [args]\n");

    for command in GROUPS.iter().flat_map(|group| group.iter()) {
        eprintln!("  {:<18} {}", command.name, command.help);
    }

    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Commands work with repo-relative paths, except those that run in the caller's directory.
    if !args
        .first()
        .is_some_and(|name| scripts::KEEP_CWD.contains(&name.as_str()))
    {
        let _ = std::env::set_current_dir(common::repo::root());
    }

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
