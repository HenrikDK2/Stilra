pub(crate) use wm_input_ops::pointer::motion;
pub(crate) mod coalesce;
pub(crate) mod follow;
#[cfg(feature = "testing")]
pub(crate) use wm_input_base::input::pointer::space;
