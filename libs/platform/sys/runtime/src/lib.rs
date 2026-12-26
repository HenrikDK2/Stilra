//! Linux clocks, descriptor polling, process limits and shared ABI definitions.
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
pub mod event;
pub mod eventfd;
pub mod file_limit;
pub mod syscall;
pub mod test_switch;
pub mod time;
#[cfg(feature = "test-switches")]
mod vclock;
#[cfg(feature = "virtual-time-control")]
pub use vclock::control as vclock_control;
pub mod vma;
