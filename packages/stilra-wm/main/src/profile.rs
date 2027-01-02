//! Profiling: the control socket is `wm-profile-glue`'s and the writers behind it are
//! `wm_profile_report::compositor`'s; `wm/main` adds the settings bisect, the issue report and the
//! process's sampling allocator.
mod bisect;
pub(crate) mod issue;
#[cfg(feature = "unit-tests")]
mod memory_tests;

use stilra_sys_profiling::heap_profile::SamplingAllocator;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: SamplingAllocator = SamplingAllocator;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_ops_base::profile::storage;
pub(crate) use wm_ops_base::profile::surfaces;
pub(crate) use wm_profile_glue::control::BISECT_TIMER;
pub(crate) use wm_profile_glue::control::TOKEN;

pub(crate) type Control =
    wm_profile_glue::control::Control<wm_profile_report::compositor::Reports<bisect::Bisect>>;
