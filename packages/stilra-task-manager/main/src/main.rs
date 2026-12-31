//! Task manager binary: resource views and process control.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

fn main() {
    // PERF: cap glibc malloc arenas before worker threads allocate.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("task-manager");
    stilra_app::command("stilra-task-manager", stilra_task_manager::run);
}
