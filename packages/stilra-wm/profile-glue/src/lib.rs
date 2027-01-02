//! What the compositor reports about itself to the profiler: the control socket, surface memory
//! gauges, session metadata and the facts of the issue report. `wm/main` writes the reports.

mod capture;
pub mod control;
pub mod evidence;
pub mod gauges;
pub mod issue;
pub mod memory;
pub mod session;
pub mod surfaces;
pub mod timed;
