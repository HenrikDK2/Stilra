//! The output list lives in `wm-output`, its `State` side in `wm_window::outputs`; re-exported so
//! `crate::state::Output` and `outputs::*` paths keep working. Here: the user data of a
//! `wl_output`, declared by this crate's handlers.

use crate::user_data::Data;
use wayland_server::Resource;
use wayland_server::protocol::wl_output::WlOutput;
pub use wm_output::outputs::*;
pub use wm_window::outputs::add_outputs;
pub(crate) use wm_window::outputs::{log_outputs, output_at, trace_outputs};

/// Output id carried by a `wl_output` object; 0 for foreign objects.
pub(crate) fn output_id(object: &WlOutput) -> u32 {
    object.data::<Data<u32>>().map(|d| d.0).unwrap_or(0)
}
