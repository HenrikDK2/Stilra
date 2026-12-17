//! NixOS VM test helpers (ports of the former nix/tests Python modules).
//!
//! `wait_event` and `diagnostics` run in the guest, `guard` and `relay` beside the driver, and
//! `stress` verifies the real stress pipeline inside the stress guest.

pub mod diagnostics;
pub mod guard;
pub mod guard_run;
pub mod jsonout;
pub mod jv;
pub mod memory;
pub mod memory_phases;
pub mod memory_snapshot;
pub mod problems;
pub mod proc;
pub mod procstate;
pub mod relay;
pub mod stress;
pub mod wait_event;

/// Fail the enclosing `Result<_, String>` function with a formatted message unless `cond` holds.
#[macro_export]
macro_rules! ensure {
    ($cond:expr, $($message:tt)+) => {
        if !$cond {
            return Err(format!($($message)+));
        }
    };
}
