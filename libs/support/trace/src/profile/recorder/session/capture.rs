//! Spilling for one capture (`Settings::spill`), as opposed to the whole process (`STILRA_PROFILE=1`).
use super::{SHARED, active, reset};

fn env_session() -> bool {
    std::env::var("STILRA_PROFILE").as_deref() == Ok("1")
}

/// Whether the settings, not the environment, switched spilling on.
pub(in crate::profile::recorder) fn scoped() -> bool {
    active() && !env_session()
}

/// Whether the segments stay on disk after a stop, for a dump to read.
pub(in crate::profile::recorder) fn outlives_stop() -> bool {
    active() && env_session()
}

/// Whether this process spills at all: the environment asked, or the first recording did.
pub(in crate::profile::recorder) fn wanted() -> bool {
    env_session() || super::super::requested().spill
}

/// The capture ended and nothing reads its segments: free the disk they used. A dump keeps its
/// own hard links.
pub(in crate::profile::recorder) fn end() {
    if scoped() {
        reset();
    }
}

/// Samples dropped because the disk writer fell behind.
pub(in crate::profile::recorder) fn dropped_samples() -> usize {
    SHARED.get().filter(|_| active()).map_or(0, |shared| {
        usize::try_from(shared.state.lock().unwrap().dropped_samples).unwrap_or(usize::MAX)
    })
}
