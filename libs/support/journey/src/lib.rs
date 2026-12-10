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
//! One case per process (nextest): [`run`] re-executes the test once into a private
//! environment (see `env.rs`), the compositor fixture once more for its clock page.
//! State and input go through the fixture; looks are checked on frame pixels.

mod app;
pub mod catalog;
mod env;
pub mod frame;
mod input;
mod journey;
mod shot;
mod wait;

pub use app::App;
pub use catalog::{Clock, Meta};
pub use frame::{Frame, Pixels, Rect};
pub use input::{BUTTON_LEFT, LEFTMETA as KEY_LEFTMETA};
pub use journey::{Journey, Options};
pub use wm::testing::{LayerInfo, WindowInfo};

/// Watchdog for a whole case: waits fail on their own well before it.
const CASE_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs `case` against a freshly booted compositor in this process's private
/// case environment. Prints the case's wall time (`journey <name>: <ms> ms`).
pub fn run(meta: &'static Meta, options: Options, case: impl FnOnce(&mut Journey)) {
    let root = env::ensure(meta.name);
    let _watchdog = stilra_test::Watchdog::start(meta.name, CASE_LIMIT);
    let start = std::time::Instant::now();
    let mut journey = Journey::boot(meta, root, options);
    let booted = start.elapsed();
    case(&mut journey);
    drop(journey);
    eprintln!(
        "journey {}: boot {} ms, total {} ms",
        meta.name,
        booted.as_millis(),
        start.elapsed().as_millis()
    );
}
