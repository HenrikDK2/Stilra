pub(in crate::profile) use wm_profile_glue::{gauges, memory::visit};
mod stats;

pub(super) use stats::start as start_stats;
pub(in crate::profile) use wm_profile_report::memory::{Window, observe_queued, write_snapshot};

use crate::State;
use stilra_trace::profile;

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
        super::storage::backing(surface, super::storage::Change::Sample);
    }
    profile::finish_memory_sample();
    Some(Window::since(start))
}
