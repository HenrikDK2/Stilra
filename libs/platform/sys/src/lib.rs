//! Safe system wrappers: syscalls, event loop and clocks, memory mappings, dmabuf and thread scheduling.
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
pub mod ancillary;
pub mod bench_host;
mod device;
pub mod fs;
pub mod inotify;
pub mod opt;
pub mod passcred;
pub mod peercred;
pub mod privilege;
pub mod process_env;
pub mod random;
pub mod rename;
pub mod scheduling;
pub mod secret;
mod socket_message;
pub mod stat_at;

pub use device::device_number;
pub use stilra_sys_mapping::{event, file_map, inherit, memory, oom, own_env, shared_mapping};
#[cfg(feature = "virtual-time-control")]
pub use stilra_sys_runtime::vclock_control;
pub use stilra_sys_runtime::{
    eventfd, file_limit, fixture_var, syscall, test_only, test_string, test_switch, test_var, time,
    vma,
};
