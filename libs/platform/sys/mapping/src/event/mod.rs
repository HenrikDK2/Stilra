//! Signals and the descriptor readiness primitives used to dispatch them.
mod signal;
pub use signal::{SignalAction, SignalSet, sigaction};
pub use signal::{SignalEvent, SignalWatch, Signals, spawn_signal_blocked};
pub use signal::{install_fault_handlers, terminating};
pub use signal::{restore_signals_in_child, unblock_termination_in_child};
pub use stilra_sys_runtime::event::*;
