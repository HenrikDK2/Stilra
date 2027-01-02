//! The compositor as a library: `main.rs` is a thin entry over [`main`]; the
//! `testing` feature adds an in-process fixture (absent from product builds).

#[macro_use]
extern crate wm_dispatch_base;

pub(crate) mod backend;
mod capture;
mod commit;
mod config;
mod ctl;
pub(crate) mod diagnostics;
pub(crate) mod drag;
use wm_boot::{args, privilege};
use wm_ops_base::dumps;
pub(crate) mod handlers;
mod input;
pub(crate) mod output;
pub(crate) mod profile;
pub(crate) mod render;
mod run;
pub(crate) mod scanout;
pub(crate) mod session;
pub(crate) mod state;
#[cfg(feature = "testing")]
pub mod testing;
pub(crate) mod trace;
mod user_data;
mod window_management;
mod xwayland;
use backend::kms::hdr_switch::Parts;
use config::overlay;
#[cfg(feature = "unit-tests")]
use input::cursor_theme;
use input::input_devices;
use output::scale;
#[cfg(feature = "unit-tests")]
use render::animation;
#[cfg(feature = "unit-tests")]
use render::effects;
use render::gpu;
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
