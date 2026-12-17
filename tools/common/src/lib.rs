//! Helpers shared by every command: repo root, git, cargo metadata, JSON, processes, scanning.
#![allow(
    dead_code,
    reason = "shared helpers are used by the parts as they land"
)]

pub mod args;
pub mod cargo;
pub mod git;
pub mod json;
pub mod process;
pub mod repo;
pub mod rustlex;
pub mod rx;
pub mod scan;
pub mod sha256;
pub mod shlex;
pub mod slot;
#[cfg(feature = "testing")]
pub mod testing;
pub mod toml;
pub mod zlib;

/// Command failure: the message goes to stderr, the exit code is 1.
pub type Result<T> = std::result::Result<T, String>;

/// Run a command body: `Ok` is exit 0; `Err(message)` prints the message and exits 1.
pub fn finish(result: Result<()>) -> std::process::ExitCode {
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// One subcommand: `<tool> <name> [args]`.
pub struct Command {
    pub name: &'static str,
    pub help: &'static str,
    pub run: fn(&[String]) -> std::process::ExitCode,
}
