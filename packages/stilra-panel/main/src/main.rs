//! Layer-shell panel binary.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate so malloc_trim reclaims RSS.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("panel");

    stilra_app::command("panel", stilra_panel::run);
}
