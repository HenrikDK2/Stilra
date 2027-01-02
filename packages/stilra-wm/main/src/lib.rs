//! The compositor as a library: `main.rs` is a thin entry over [`main`]; the
//! `testing` feature opens it to the in-process fixture (`wm-journey`) (absent from product builds).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub(crate) mod backend;
mod capture;
mod commit;
mod config;
mod ctl;
use wm_boot::{args, privilege};
use wm_ops_base::dumps;
pub(crate) mod handlers;
mod input;
/// Items of this crate that `wm-journey` and the unit tests use.
#[cfg(feature = "testing")]
pub mod internals;
pub(crate) mod output;
pub(crate) mod profile;
mod run;
pub(crate) mod session;
pub(crate) mod state;
mod user_data;
use backend::kms::session::Parts;
use state::State;

/// Links this library into the `unit` test binary, whose tests register themselves.
#[cfg(feature = "unit-tests")]
pub fn link_unit_tests() {}

/// The built-in configuration, as `stilra config default` prints it.
pub fn default_config() -> &'static str {
    wm_core::config::DEFAULT_CONFIG
}

/// Validates the settings file at `path`, else the default location; the errors on failure.
/// A valid file can still have warnings.
pub fn check_config(path: Option<std::path::PathBuf>) -> Result<Vec<String>, Vec<String>> {
    wm_boot::config_source::check(path)
}

/// The compositor process entry: parse arguments, run, map errors to an exit code.
pub fn main() -> std::process::ExitCode {
    // First, before arguments, config, sockets, seat or secrets: see `dumps`.
    if let Err(error) = dumps::protect() {
        stilra_log::fatal(format_args!("cannot disable core dumps: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    stilra_sys::memory::tune_heap(2);

    let keeper = std::env::args_os().skip(1).eq(["--display-keeper"]);

    // May re-exec; ambient capabilities survive that exec, so this comes before `startup`.
    if !keeper && let Err(error) = wm_gpu::options::Selection::prepare() {
        stilra_log::fatal(format_args!("cannot disable Vulkan layers: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    // Still single-threaded: see `privilege`.
    if let Err(error) = privilege::startup(!keeper) {
        stilra_log::fatal(format_args!("cannot restrict capabilities: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    if keeper {
        return wm_kms::keeper::serve();
    }
    run::entry()
}
