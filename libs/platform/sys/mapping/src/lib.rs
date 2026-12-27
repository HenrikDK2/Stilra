//! Guarded Linux mappings, signal handlers and child process state restoration.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for system interfaces."
)]

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
compile_error!("stilra-sys implements the Linux x86_64 LP64 ABI");
#[cfg(feature = "test-switches")]
use stilra_sys_runtime::fixture_var;
use stilra_sys_runtime::{file_limit, syscall, time, vma};

pub mod event;
mod fault_guard;
pub mod file_map;
pub mod inherit;
pub mod memory;
pub mod oom;
pub mod own_env;
pub mod shared_mapping;
