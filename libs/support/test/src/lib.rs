//! Test support shared by every crate's tests: a sandbox directory with XDG
//! environment, child processes that die with the test, a hang watchdog and
//! blocking descriptor waits, and a seeded robustness check for parsers.
//!
//! Add as a dev-dependency only. Waits block on events and never sleep or poll;
//! their timeouts only turn a hung test into a failure.
//!
//! ```text
//! use stilra_test::{KillOnDrop, Sandbox};
//! use std::process::Command;
//!
//! let sandbox = Sandbox::new("example");
//! let mut command = Command::new("true");
//! sandbox.apply_xdg(&mut command);
//!
//! let mut child = KillOnDrop::spawn(&mut command).unwrap();
//! assert!(child.wait().unwrap().success());
//! ```

mod capture_dump;
mod mutation;
pub mod needs;
mod process;
mod robustness;
mod sandbox;
mod wait;
mod watchdog;

pub use capture_dump::{CaptureDump, DumpFormat};
pub use needs::{Check, needs};
pub use process::KillOnDrop;
pub use robustness::{AllocationCap, robustness, robustness_capped};
pub use sandbox::Sandbox;
pub use stilra_sys_profiling::allocation_probe::AllocationProbe;
pub use wait::{Deadline, HANG_TIMEOUT, Ready, wait_readable, wait_ready, wait_until};
pub use watchdog::Watchdog;

/// The profiler records the whole process: a test that starts or stops it holds this.
pub fn profiler_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
