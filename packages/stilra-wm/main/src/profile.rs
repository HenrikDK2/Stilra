//! Profiling: the control socket and what it reads from `State` live in `wm-profile-glue`;
//! `wm/main` adds the settings bisect, the report writers and the process's sampling allocator.
mod bisect;
mod dump;
mod evidence;
#[cfg(feature = "unit-tests")]
mod evidence_scored;
mod host;
pub(crate) mod issue;
mod memory;

use stilra_sys_profiling::heap_profile::SamplingAllocator;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: SamplingAllocator = SamplingAllocator;

pub(crate) use wm_ops_base::profile::motion;
pub(crate) use wm_ops_base::profile::storage;
pub(crate) use wm_ops_base::profile::surfaces;
pub(crate) use wm_profile_glue::control::{BISECT_TIMER, TOKEN, remember_app_id};

pub(crate) type Control = wm_profile_glue::control::Control<host::Reports>;
