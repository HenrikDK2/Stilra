//! wm's own journeys: [`stilra_journey`] with the compositor fixture in the test process,
//! so a case sees the fixture's whole API (`Deref` to [`Fixture`]). wm's test crates
//! depend on this crate under the name `stilra-journey`, so their cases read as any
//! app's. App crates use `stilra-journey` itself, which drives this crate's `journey-wm`
//! binary in a process of its own.

pub use stilra_journey::*;
pub mod testing;
use testing::Fixture;

/// The running case on the in-process fixture.
pub type Journey = stilra_journey::Journey<Fixture>;

/// [`stilra_journey::run`] with the compositor in process.
pub fn run(meta: &'static Meta, options: Options, case: impl FnOnce(&mut Journey)) {
    run_with_env(meta, options, &[], case);
}

/// [`stilra_journey::run_with_env`] with the compositor in process.
pub fn run_with_env(
    meta: &'static Meta,
    options: Options,
    environment: &[(&str, &str)],
    case: impl FnOnce(&mut Journey),
) {
    run_on::<Fixture>(meta, options, environment, case);
}
