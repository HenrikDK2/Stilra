//! The output list lives in `wm-output`, its `State` side in `wm_window::outputs`; re-exported so
//! `crate::state::Output` and `outputs::*` paths keep working. The user data of a `wl_output` is
//! declared with its global in `wm_dispatch_base`.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::output_globals::output_id;
pub use wm_output::outputs::*;
#[cfg(feature = "unit-tests")]
pub use wm_window::outputs::add_outputs;
pub(crate) use wm_window::outputs::log_outputs;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::outputs::output_at;
