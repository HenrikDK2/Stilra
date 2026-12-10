//! `stilra-dev`: the one repository dev tool.
//!
//! Layout: one directory per owner under `src/`; each exposes `COMMANDS` from its `mod.rs` and
//! is listed once in `GROUPS`. Parts fill their own directory and never touch each other's.
//! Shared helpers live in `common`. Exit code 0 is success; a failing command prints to stderr.

mod bench;
mod checks;
mod common;
mod hooks;
mod ops;

use std::process::ExitCode;

/// One subcommand: `stilra-dev <name> [args]`.
pub struct Command {
    pub name: &'static str,
    pub help: &'static str,
    pub run: fn(&[String]) -> ExitCode,
}

const GROUPS: &[&[Command]] = &[
    checks::COMMANDS,
    ops::COMMANDS,
    bench::COMMANDS,
    hooks::COMMANDS,
];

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
        Some(command) => (command.run)(rest),
        None => usage(),
    }
}
