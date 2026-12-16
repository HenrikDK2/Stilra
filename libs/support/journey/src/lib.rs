//! Tier-1 journey harness: the compositor (in process, headless Vulkan, which is
//! lavapipe without a GPU) and real Stilra apps (child processes on socket pairs)
//! driven from one test process on the virtual clock.
//!
//! A case is a `#[test]` beside the package it protects, in
//! `<package>/tests/journey_*.rs`, with a [`Meta`] const naming its risk:
//!
//! ```text
//! const SEEK_PLACEMENT: Meta = Meta { name: "seek_placement", .. };
//!
//! #[test]
//! fn seek_placement() {
//!     stilra_journey::run(&SEEK_PLACEMENT, Options::default(), |journey| { .. });
//! }
//!
//! stilra_journey::catalog!(SEEK_PLACEMENT);
//! ```
//!
//! One case per process (nextest; under `cargo test` [`run`] starts each case in a
//! process of its own): [`run`] re-executes the test once into a private
//! environment (see `env.rs`), the compositor fixture once more for its clock page.
//! A case needing something the host may lack asks [`needs`] first and returns on
//! `false`: the skip is recorded as SKIPPED (see `stilra_test::needs`), never a pass.
//! State and input go through the fixture; looks are checked on frame pixels.

pub mod activity;
mod app;
pub mod appsmisc;
pub mod capture;
pub mod catalog;
pub mod compositor;
mod desktop;
mod env;
pub mod files_a;
pub mod files_b;
pub mod frame;
pub mod hdr;
pub mod icon_theme;
mod input;
mod journey;
pub mod lockgreet;
pub mod notify;
pub mod panel;
pub mod portalshare;
mod shot;
mod window;

pub use app::App;
pub use catalog::{Clock, Meta};
pub use desktop::Desktop;
pub use frame::{Frame, Pixels, Rect};
pub use input::{BUTTON_LEFT, BUTTON_RIGHT, LEFTMETA as KEY_LEFTMETA};
pub use journey::{Journey, Options};
pub use stilra_test::needs;
pub use wm::testing::Codes;
pub use wm::testing::{AnimationState, Control, Fixture, Input, LayerInfo, WindowInfo};

/// Watchdog for a whole case: waits fail on their own well before it.
const CASE_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs `case` against a freshly booted compositor in this process's private
/// case environment. Case wall time is nextest's per-test duration. Start processes
/// and other resources inside `case`: entering the environment re-execs the test, so
/// anything made before `run` is orphaned without its `Drop`.
pub fn run(meta: &'static Meta, options: Options, case: impl FnOnce(&mut Journey)) {
    run_with_env(meta, options, &[], case);
}

/// The real `stilra-wallpaper` app, built when missing, for a case with its own desktop that
/// starts the wallpaper itself. Call it before [`run`], while cargo still has its environment.
pub fn wallpaper_app() -> std::path::PathBuf {
    desktop::ensure_wallpaper();
    desktop::wallpaper_binary()
}

/// Runs a case with explicit environment values in its private re-executed process.
/// Values reach the compositor before boot and its app children. Harness-owned
/// settings take precedence. Does not change the caller's environment.
pub fn run_with_env(
    meta: &'static Meta,
    options: Options,
    environment: &[(&str, &str)],
    case: impl FnOnce(&mut Journey),
) {
    if options.desktop.standard() {
        desktop::ensure_wallpaper();
    }
    let Some(root) = env::ensure(meta.name, environment) else {
        return;
    };
    let _watchdog = stilra_test::Watchdog::start(meta.name, CASE_LIMIT);
    let mut journey = Journey::boot(meta, root, options);
    case(&mut journey);
}
