//! What a running compositor writes about itself: dumps, memory checkpoints, `profiler.json`
//! and the start of a recording.

mod dump;
mod evidence;
#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod evidence_scored;
mod host;
mod memory;

pub use host::{Bisection, Reports};
#[cfg(feature = "unit-tests")]
pub use memory::{Observed, observe};
