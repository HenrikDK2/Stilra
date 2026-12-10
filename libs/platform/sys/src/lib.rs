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
pub mod allocation_probe;
pub mod ancillary;
pub mod bilinear;
pub mod color;
pub mod color_hdr;
pub mod color_lut;
pub mod device;
pub mod dmabuf;
pub mod drm;
pub mod evdev;
pub mod event;
pub mod eventfd;
mod fault_guard;
pub mod file_limit;
pub mod fs;
pub mod heap_profile;
pub mod inherit;
pub mod inotify;
pub mod memory;
pub mod oom;
pub mod opacity;
pub mod peercred;
pub mod perf;
pub mod pool;
pub mod process_output;
pub mod rename;
pub mod scheduling;
pub mod secret;
#[path = "../shaders/mod.rs"]
pub mod shaders;
pub mod shared_mapping;
pub mod shm_dmabuf;
mod syscall;
pub mod time;
#[cfg(feature = "virtual-time")]
mod vclock;
#[cfg(feature = "virtual-time-control")]
pub use vclock::control as vclock_control;
pub mod vk;
pub mod vma;
pub mod zstd;
