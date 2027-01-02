#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_ops::pointer::button;
pub(crate) use wm_input_ops::pointer::motion;
pub(crate) mod coalesce;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_base::input::pointer::constrain;
pub(crate) mod follow;
pub(crate) mod frame_motion;
pub(crate) mod grab;
#[cfg(feature = "unit-tests")]
mod hit_tests;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_base::input::pointer::space;
mod state;

pub(crate) use wm_input_base::input::pointer::{PointerEventState, PointerEventStateApi};
