//! `wm-portal [--ensure]`. Spawned by wm; `--ensure` is the D-Bus activation
//! fallback.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use stilra_app::command_status;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate.
    stilra_sys::memory::tune_heap(2);
    if !stilra_log::in_session() {
        std::process::exit(1);
    }

    let _logs = stilra_log::init("wm-portal");

    let arguments: Vec<String> = std::env::args().skip(1).collect();

    match arguments.as_slice() {
        [] => command_status("wm-portal", || {
            stilra_app::profiling::on_exit("wm-portal", wm_portal::serve)?;
            Ok(0)
        }),
        [flag] if flag == "--ensure" => command_status("wm-portal --ensure", || {
            let appeared = stilra_app::profiling::on_exit("wm-portal", wm_portal::ensure)?;

            Ok(wm_portal::ensure_exit_status(appeared))
        }),
        _ => {
            stilra_log::warn!("app", "usage: stilra-portal [--ensure]");
            stilra_log::flush();
            std::process::exit(2)
        }
    }
}
