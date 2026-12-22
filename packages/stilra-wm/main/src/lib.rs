//! The compositor as a library: `main.rs` is a thin entry over [`main`]; the
//! `testing` feature adds an in-process fixture (absent from product builds).

mod args;
mod backend;
mod capture;
mod commit;
mod config;
mod ctl;
mod diagnostics;
mod drag;
mod dumps;
mod handlers;
mod input;
mod keeper;
mod output;
mod privilege;
mod profile;
mod render;
mod run;
mod session;
mod state;
#[cfg(feature = "testing")]
pub mod testing;
mod trace;
mod xwayland;
use backend::kms::hdr_switch::Parts;
use config::{notice, overlay};
use input::{cursor_theme, input_devices};
use output::scale;
use render::{animation, effects, gpu};
use session::{autostart, socket, spawn};
use state::State;

/// The built-in configuration, as `stilra config default` prints it.
pub fn default_config() -> &'static str {
    wm_core::config::DEFAULT_CONFIG
}

/// Validates the settings file at `path`, else the default location; the errors on failure.
/// A valid file can still have warnings.
pub fn check_config(path: Option<std::path::PathBuf>) -> Result<Vec<String>, Vec<String>> {
    config::check(path)
}

/// The compositor process entry: parse arguments, run, map errors to an exit code.
pub fn main() -> std::process::ExitCode {
    // First, before arguments, config, sockets, seat or secrets: see `dumps`.
    if let Err(error) = dumps::protect() {
        stilra_log::fatal(format_args!("cannot disable core dumps: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    // opt-switch: owner=lead since=2026-12-16
    if stilra_sys::opt!("wm-heap-tune") {
        stilra_sys::opt_active!("wm-heap-tune");
        stilra_sys::memory::tune_heap(2);
    }

    let keeper = std::env::args_os().skip(1).eq(["--display-keeper"]);

    // May re-exec; ambient capabilities survive that exec, so this comes before `startup`.
    if !keeper && let Err(error) = gpu::Selection::prepare() {
        stilra_log::fatal(format_args!("cannot disable Vulkan layers: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    // Still single-threaded: see `privilege`.
    if let Err(error) = privilege::startup(!keeper) {
        stilra_log::fatal(format_args!("cannot restrict capabilities: {error}"));
        return std::process::ExitCode::FAILURE;
    }

    if keeper {
        return keeper::serve();
    }
    diagnostics::run(run::run)
}
