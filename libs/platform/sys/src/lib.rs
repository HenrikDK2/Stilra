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
pub mod event;
pub mod eventfd;
mod fault_guard;
pub mod file_limit;
pub mod file_map;
pub mod fs;
pub mod inherit;
pub mod inotify;
pub mod memory;
pub mod oom;
pub mod opt;
pub mod own_env;
pub mod passcred;
pub mod peercred;
pub mod privilege;
pub mod process_env;
pub mod random;
pub mod rename;
pub mod scheduling;
pub mod secret;
pub mod shared_mapping;
mod socket_message;
pub mod stat_at;
pub mod syscall;
pub mod test_switch;
pub mod time;
#[cfg(feature = "test-switches")]
mod vclock;
#[cfg(feature = "virtual-time-control")]
pub use vclock::control as vclock_control;
pub mod vma;
