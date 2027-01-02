pub(crate) mod button;
pub(crate) mod coalesce;
pub(crate) use wm_input_base::input::pointer::constrain;
pub(crate) mod follow;
pub(crate) mod frame_motion;
pub(crate) mod grab;
#[cfg(feature = "unit-tests")]
mod hit_tests;
pub(crate) mod motion;
mod recorder;
pub(crate) use wm_input_base::input::pointer::space;
mod state;

pub(crate) use wm_input_base::input::pointer::{
    PointerEventState, PointerEventStateApi, PointerEventStateLocal,
};
