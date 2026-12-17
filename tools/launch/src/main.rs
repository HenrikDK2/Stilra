//! `stilra-launch`: the former Python launchers (`session`, `sandbox`, `seed-target`).
//!
//! Own crate so it builds without the large dev tool and outside the worktree `.target`.

mod commands;
mod host;
mod nix_prep;
mod nix_prep_record;
mod nix_prep_source;
mod nix_prep_state;
mod nix_prep_store;
mod sandbox;
mod sandbox_env;
mod seed;
mod seed_dep_info;
mod seed_donor;
mod session;
mod session_runtime;

use std::process::ExitCode;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;

fn main() -> ExitCode {
    // Every command works with repo-relative paths.
    let _ = std::env::set_current_dir(common::repo::root());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let found = args
        .split_first()
        .and_then(|(name, rest)| Some((commands::COMMANDS.iter().find(|c| c.name == name)?, rest)));

    if let Some((command, rest)) = found {
        return (command.run)(rest);
    }

    eprintln!("usage: stilra-launch <command> [args]\n");

    for command in commands::COMMANDS {
        eprintln!("  {:<12} {}", command.name, command.help);
    }

    ExitCode::from(2)
}
