pub use crate::output::outputs::Output;
#[cfg(feature = "testing")]
pub use wm_state::Surface;
pub(crate) use wm_window::init;
pub(crate) mod time_scale;

pub use wm_state::State;
