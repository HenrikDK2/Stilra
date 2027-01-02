use wm_profile_glue::{gauges, memory::visit};
mod stats;

pub(super) use crate::memory::{Window, observe_queued, write_snapshot};
pub(super) use stats::start as start_stats;

use stilra_trace::profile;
use wm_state::State;

pub(super) fn sample(state: &State) -> Option<Window> {
    if !profile::enabled() {
        return None;
    }

    let start = stilra_sys::time::monotonic_ns();
    profile::instant!("memory-sample-begin");
    visit(state, &mut |gauge| {
        if gauge.traced {
            profile::memory(gauge.name, gauge.bytes, gauge.owner.1, gauge.size);
        }
    });
    for surface in &state.surfaces {
        wm_ops_base::profile::storage::backing(
            surface,
            wm_ops_base::profile::storage::Change::Sample,
        );
    }
    profile::finish_memory_sample();
    Some(Window::since(start))
}

/// What one observation says about itself, for the compositor fixture test in `wm/main`.
#[cfg(feature = "unit-tests")]
pub use stats::{Observed, observe};
